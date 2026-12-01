//! Authenticated per-session UDP transport. No address or room is learned from plaintext.
use crate::wire::VoiceFrame;
use chacha20poly1305::{
    ChaCha20Poly1305, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use prost::Message;
use std::{
    collections::HashMap,
    net::SocketAddr,
    time::{Duration, Instant},
};
const HEADER: usize = 28;
const MAX_SESSIONS: usize = 4096;
#[derive(Default)]
struct Replay {
    highest: Option<u64>,
    seen: u128,
}
impl Replay {
    fn accept(&mut self, seq: u64) -> bool {
        match self.highest {
            None => {
                self.highest = Some(seq);
                self.seen = 1;
                true
            }
            Some(high) if seq > high => {
                let gap = seq - high;
                self.seen = if gap >= 128 {
                    1
                } else {
                    (self.seen << gap) | 1
                };
                self.highest = Some(seq);
                true
            }
            Some(high) => {
                let gap = high - seq;
                if gap >= 128 || self.seen & (1u128 << gap) != 0 {
                    return false;
                }
                self.seen |= 1u128 << gap;
                true
            }
        }
    }
}
struct Member {
    session: String,
    user: String,
    channel: String,
    c2s: [u8; 32],
    s2c: [u8; 32],
    addr: Option<SocketAddr>,
    replay: Replay,
    out_seq: u64,
    window: Instant,
    count: u32,
    last: Instant,
}
impl Drop for Member {
    fn drop(&mut self) {
        self.c2s.fill(0);
        self.s2c.fill(0);
    }
}
#[derive(Default)]
pub struct Relay {
    members: HashMap<[u8; 16], Member>,
}
fn bytes<const N: usize>(event: &serde_json::Value, key: &str) -> Option<[u8; N]> {
    hex::decode(event[key].as_str()?).ok()?.try_into().ok()
}
fn nonce(seq: u64) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&seq.to_be_bytes());
    n
}
fn encrypt(route: &[u8; 16], key: &[u8; 32], seq: u64, body: &[u8]) -> Option<Vec<u8>> {
    let mut header = [0u8; HEADER];
    header[..2].copy_from_slice(&0x0010u16.to_be_bytes());
    header[2..4].copy_from_slice(&1u16.to_be_bytes());
    header[4..20].copy_from_slice(route);
    header[20..].copy_from_slice(&seq.to_be_bytes());
    let cipher = ChaCha20Poly1305::new_from_slice(key).ok()?;
    let n = Nonce::from(nonce(seq));
    let body = cipher
        .encrypt(
            &n,
            Payload {
                msg: body,
                aad: &header,
            },
        )
        .ok()?;
    let mut packet = header.to_vec();
    packet.extend_from_slice(&body);
    Some(packet)
}
impl Relay {
    pub fn clear(&mut self) {
        self.members.clear();
    }
    pub fn event(&mut self, event: &serde_json::Value) {
        let Some(session) = event["session_id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 128)
        else {
            return;
        };
        match event["type"].as_str() {
            Some("leave") => {
                self.members.retain(|_, m| m.session != session);
            }
            Some("join") => {
                let (Some(route), Some(c2s), Some(s2c), Some(channel), Some(user)) = (
                    bytes(event, "route_id"),
                    bytes(event, "c2s_key"),
                    bytes(event, "s2c_key"),
                    event["channel_id"].as_str(),
                    event["user_id"].as_str(),
                ) else {
                    return;
                };
                if channel.is_empty() || channel.len() > 128 || user.len() > 128 {
                    return;
                }
                self.members.retain(|_, m| m.session != session);
                if self.members.len() >= MAX_SESSIONS {
                    return;
                }
                self.members.insert(
                    route,
                    Member {
                        session: session.into(),
                        user: user.into(),
                        channel: channel.into(),
                        c2s,
                        s2c,
                        addr: None,
                        replay: Replay::default(),
                        out_seq: 0,
                        window: Instant::now(),
                        count: 0,
                        last: Instant::now(),
                    },
                );
            }
            _ => {}
        }
    }
    /// Verify before updating replay state, endpoint or source attribution.
    pub fn receive(&mut self, packet: &[u8], src: SocketAddr) -> Vec<(SocketAddr, Vec<u8>)> {
        if packet.len() < HEADER + 16
            || packet.len() > crate::MAX_UDP_PACKET
            || packet[..4] != [0, 0x10, 0, 1]
        {
            return vec![];
        }
        let Ok(route) = <[u8; 16]>::try_from(&packet[4..20]) else {
            return vec![];
        };
        let Ok(seq_bytes) = <[u8; 8]>::try_from(&packet[20..28]) else {
            return vec![];
        };
        let seq = u64::from_be_bytes(seq_bytes);
        let Some(member) = self.members.get_mut(&route) else {
            return vec![];
        };
        if member.window.elapsed() >= Duration::from_secs(1) {
            member.window = Instant::now();
            member.count = 0;
        }
        if member.count >= 120 {
            return vec![];
        }

        let Ok(cipher) = ChaCha20Poly1305::new_from_slice(&member.c2s) else {
            return vec![];
        };
        let n = Nonce::from(nonce(seq));
        let Ok(body) = cipher.decrypt(
            &n,
            Payload {
                msg: &packet[HEADER..],
                aad: &packet[..HEADER],
            },
        ) else {
            return vec![];
        };
        let Ok(mut frame) = VoiceFrame::decode(body.as_slice()) else {
            return vec![];
        };
        if frame.channel_id != member.channel
            || !frame.sender_session_id.is_empty()
            || !frame.sender_user_id.is_empty()
            || frame.opus.len() > 1275
            || seq == u64::MAX
            || !member.replay.accept(seq)
        {
            return vec![];
        }
        member.count += 1;
        member.addr = Some(src);
        member.last = Instant::now();
        if frame.opus.is_empty() {
            return vec![];
        }
        frame.sender_session_id = member.session.clone();
        frame.sender_user_id = member.user.clone();
        let channel = member.channel.clone();
        let body = frame.encode_to_vec();
        let mut output = Vec::new();
        for (target_route, target) in &mut self.members {
            if *target_route == route
                || target.channel != channel
                || target.last.elapsed() > Duration::from_secs(30)
                || target.out_seq == u64::MAX
            {
                continue;
            }
            if let Some(addr) = target.addr
                && let Some(packet) = encrypt(target_route, &target.s2c, target.out_seq, &body)
            {
                target.out_seq += 1;
                if packet.len() <= crate::MAX_UDP_PACKET {
                    output.push((addr, packet));
                }
            }
        }
        output
    }
}
#[cfg(test)]
mod tests {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/secure.rs"));
}
