use super::{ChaCha20Poly1305, HEADER, Nonce, Payload, Relay, Replay, VoiceFrame, encrypt, nonce};

fn event(session: &str, user: &str, route: u8, key: u8, channel: &str) -> serde_json::Value {
    serde_json::json!({"type":"join","session_id":session,"user_id":user,"route_id":hex::encode([route;16]),"c2s_key":hex::encode([key;32]),"s2c_key":hex::encode([key+1;32]),"channel_id":channel})
}
fn packet(route: u8, key: u8, seq: u64, opus: &[u8]) -> Vec<u8> {
    encrypt(
        &[route; 16],
        &[key; 32],
        seq,
        &VoiceFrame {
            voice_seq: seq as u32,
            timestamp: 0,
            channel_id: "voice-uuid".into(),
            sender_session_id: String::new(),
            sender_user_id: String::new(),
            opus: opus.into(),
        }
        .encode_to_vec(),
    )
    .unwrap()
}
#[test]
fn relay_authenticates_reencrypts_stamps_rejects_replay_and_revokes() {
    let mut relay = Relay::default();
    relay.event(&event("a", "alice", 1, 10, "voice-uuid"));
    relay.event(&event("b", "bob", 2, 20, "voice-uuid"));
    relay.event(&event("c", "other", 3, 30, "elsewhere"));
    let a = "127.0.0.1:10001".parse().unwrap();
    let b = "127.0.0.1:10002".parse().unwrap();
    assert!(relay.receive(&packet(2, 20, 0, &[]), b).is_empty());
    assert!(relay.receive(&packet(1, 11, 0, b"bad key"), a).is_empty());
    let good = packet(1, 10, 0, b"opus");
    let out = relay.receive(&good, a);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].0, b);
    let n = Nonce::from(nonce(0));
    let clear = ChaCha20Poly1305::new_from_slice(&[21; 32])
        .unwrap()
        .decrypt(
            &n,
            Payload {
                msg: &out[0].1[HEADER..],
                aad: &out[0].1[..HEADER],
            },
        )
        .unwrap();
    let frame = VoiceFrame::decode(clear.as_slice()).unwrap();
    assert_eq!(frame.sender_session_id, "a");
    assert_eq!(frame.sender_user_id, "alice");
    assert_eq!(frame.opus, b"opus");
    assert!(relay.receive(&good, a).is_empty());
    relay.event(&serde_json::json!({"type":"leave","session_id":"a"}));
    assert!(relay.receive(&packet(1, 10, 1, b"opus"), a).is_empty());
}
#[test]
fn replay_window_allows_reordering_but_never_duplicates_or_old_packets() {
    let mut r = Replay::default();
    assert!(r.accept(100));
    assert!(r.accept(99));
    assert!(!r.accept(99));
    assert!(r.accept(200));
    assert!(!r.accept(1));
    assert!(r.accept(199));
}
use chacha20poly1305::{KeyInit, aead::Aead};
use prost::Message;
