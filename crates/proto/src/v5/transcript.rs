//! Bytes signed during the handshake. They are built from field values, never from
//! protobuf or JSON encoding, so every codec and every language produces the same bytes.
//!
//! `LP(x)` is a 4-byte big-endian length then `x`; `CAPS` is a 4-byte count then each
//! capability number as 4 bytes, ascending.

use super::Capability;

/// TLS exporter label of the channel binding (32 bytes, no context).
pub const EXPORTER_LABEL: &[u8] = b"EXPORTER-VNOX-LNEx-v5-channel-binding";
const SERVER_CONTEXT: &[u8] = b"VNOX-LNEx-v5-server-hello\0";
const CLIENT_CONTEXT: &[u8] = b"VNOX-LNEx-v5-client-auth\0";

/// Fields of `ServerHello` covered by the server signature.
#[derive(Debug, Clone, Copy)]
pub struct ServerHelloFields<'a> {
    pub protocol_min: u32,
    pub protocol_max: u32,
    pub capabilities: &'a [Capability],
    pub node_name: &'a str,
    pub private_mode: bool,
    pub server_pubkey: &'a [u8],
    pub challenge: &'a [u8],
}

/// Fields of `ClientAuth` covered by the client signature.
#[derive(Debug, Clone, Copy)]
pub struct ClientAuthFields<'a> {
    pub protocol_version: u32,
    pub capabilities: &'a [Capability],
    pub client_pubkey: &'a [u8],
    pub nickname: &'a str,
    pub account_proof: &'a [u8],
}

/// Bytes the server identity key signs.
pub fn server_transcript(binding: &[u8], f: &ServerHelloFields<'_>) -> Vec<u8> {
    let mut out = SERVER_CONTEXT.to_vec();
    put_lp(&mut out, binding);
    out.extend_from_slice(&f.protocol_min.to_be_bytes());
    out.extend_from_slice(&f.protocol_max.to_be_bytes());
    put_caps(&mut out, f.capabilities);
    put_lp(&mut out, f.node_name.as_bytes());
    out.push(u8::from(f.private_mode));
    put_lp(&mut out, f.server_pubkey);
    put_lp(&mut out, f.challenge);
    out
}

/// Bytes the client identity key signs. It repeats the server key, challenge and server
/// signature so the signature is valid for this exchange only.
pub fn client_transcript(
    binding: &[u8],
    server_pubkey: &[u8],
    challenge: &[u8],
    server_signature: &[u8],
    f: &ClientAuthFields<'_>,
) -> Vec<u8> {
    let mut out = CLIENT_CONTEXT.to_vec();
    put_lp(&mut out, binding);
    put_lp(&mut out, server_pubkey);
    put_lp(&mut out, challenge);
    put_lp(&mut out, server_signature);
    out.extend_from_slice(&f.protocol_version.to_be_bytes());
    put_caps(&mut out, f.capabilities);
    put_lp(&mut out, f.client_pubkey);
    put_lp(&mut out, f.nickname.as_bytes());
    put_lp(&mut out, f.account_proof);
    out
}

fn put_lp(out: &mut Vec<u8>, bytes: &[u8]) {
    // Every signed field is far below u32::MAX; saturating keeps the layout total.
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
}

fn put_caps(out: &mut Vec<u8>, caps: &[Capability]) {
    let mut numbers: Vec<u32> = caps.iter().map(|c| *c as i32 as u32).collect();
    numbers.sort_unstable();
    numbers.dedup();
    out.extend_from_slice(&(numbers.len() as u32).to_be_bytes());
    for n in numbers {
        out.extend_from_slice(&n.to_be_bytes());
    }
}
