//! Signed-byte layout from the LNEx v5 specification. Expected bytes are written out by hand
//! so the test does not reuse the code under test.
use vnox_proto::v5::codes::Capability;
use vnox_proto::v5::transcript::{
    ClientAuthFields, EXPORTER_LABEL, ServerHelloFields, client_transcript, server_transcript,
};

fn lp(bytes: &[u8]) -> Vec<u8> {
    let mut out = (bytes.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(bytes);
    out
}

fn u32be(n: u32) -> Vec<u8> {
    n.to_be_bytes().to_vec()
}

const BINDING: [u8; 4] = [1, 2, 3, 4];
const SERVER_KEY: [u8; 3] = [9, 9, 9];
const CHALLENGE: [u8; 2] = [7, 8];

fn server_fields<'a>(caps: &'a [Capability]) -> ServerHelloFields<'a> {
    ServerHelloFields {
        protocol_min: 5,
        protocol_max: 6,
        capabilities: caps,
        node_name: "Узел",
        private_mode: true,
        server_pubkey: &SERVER_KEY,
        challenge: &CHALLENGE,
    }
}

#[test]
fn exporter_label_is_the_v5_label() {
    assert_eq!(EXPORTER_LABEL, b"EXPORTER-VNOX-LNEx-v5-channel-binding");
}

#[test]
fn server_transcript_matches_the_documented_layout() {
    let caps = [Capability::Forums, Capability::LiveProfiles];
    let mut expected = b"VNOX-LNEx-v5-server-hello\0".to_vec();
    expected.extend(lp(&BINDING));
    expected.extend(u32be(5));
    expected.extend(u32be(6));
    expected.extend(u32be(2));
    expected.extend(u32be(1)); // LIVE_PROFILES first: ascending order
    expected.extend(u32be(4)); // FORUMS
    expected.extend(lp("Узел".as_bytes()));
    expected.push(1);
    expected.extend(lp(&SERVER_KEY));
    expected.extend(lp(&CHALLENGE));
    assert_eq!(server_transcript(&BINDING, &server_fields(&caps)), expected);
}

#[test]
fn capability_order_does_not_change_the_bytes() {
    let a = [Capability::Forums, Capability::LiveProfiles];
    let b = [Capability::LiveProfiles, Capability::Forums];
    assert_eq!(
        server_transcript(&BINDING, &server_fields(&a)),
        server_transcript(&BINDING, &server_fields(&b))
    );
}

#[test]
fn modified_capability_list_changes_the_server_transcript() {
    let a = [Capability::Forums];
    let b = [Capability::Forums, Capability::LivekitVoice];
    assert_ne!(
        server_transcript(&BINDING, &server_fields(&a)),
        server_transcript(&BINDING, &server_fields(&b))
    );
}

#[test]
fn another_tls_connection_changes_both_transcripts() {
    let caps = [Capability::Forums];
    let other = [4, 3, 2, 1];
    assert_ne!(
        server_transcript(&BINDING, &server_fields(&caps)),
        server_transcript(&other, &server_fields(&caps))
    );
    let auth = ClientAuthFields {
        protocol_version: 5,
        capabilities: &caps,
        client_pubkey: &[5, 5],
        nickname: "ник",
        account_proof: &[6],
    };
    assert_ne!(
        client_transcript(&BINDING, &SERVER_KEY, &CHALLENGE, &[3; 4], &auth),
        client_transcript(&other, &SERVER_KEY, &CHALLENGE, &[3; 4], &auth)
    );
}

#[test]
fn client_transcript_matches_the_documented_layout() {
    let caps = [Capability::LivekitVoice, Capability::Forums];
    let server_signature = [3u8; 4];
    let auth = ClientAuthFields {
        protocol_version: 5,
        capabilities: &caps,
        client_pubkey: &[5, 5],
        nickname: "ник",
        account_proof: &[6, 6, 6],
    };
    let mut expected = b"VNOX-LNEx-v5-client-auth\0".to_vec();
    expected.extend(lp(&BINDING));
    expected.extend(lp(&SERVER_KEY));
    expected.extend(lp(&CHALLENGE));
    expected.extend(lp(&server_signature));
    expected.extend(u32be(5));
    expected.extend(u32be(2));
    expected.extend(u32be(4)); // FORUMS
    expected.extend(u32be(6)); // LIVEKIT_VOICE
    expected.extend(lp(&[5, 5]));
    expected.extend(lp("ник".as_bytes()));
    expected.extend(lp(&[6, 6, 6]));
    assert_eq!(
        client_transcript(&BINDING, &SERVER_KEY, &CHALLENGE, &server_signature, &auth),
        expected
    );
}

#[test]
fn client_transcript_covers_the_server_signature() {
    let caps = [Capability::Forums];
    let auth = ClientAuthFields {
        protocol_version: 5,
        capabilities: &caps,
        client_pubkey: &[5, 5],
        nickname: "n",
        account_proof: &[],
    };
    assert_ne!(
        client_transcript(&BINDING, &SERVER_KEY, &CHALLENGE, &[1; 4], &auth),
        client_transcript(&BINDING, &SERVER_KEY, &CHALLENGE, &[2; 4], &auth)
    );
}
