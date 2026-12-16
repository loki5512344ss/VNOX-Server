use super::*;
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use vnox_gateway::{
    net::handshake,
    proto::v5::{
        self, Capability, ClientAuth, ServerHello, client_frame, server_frame,
        transcript::{ClientAuthFields, ServerHelloFields, client_transcript, server_transcript},
    },
};

fn hello_fields<'a>(hello: &'a ServerHello, caps: &'a [Capability]) -> ServerHelloFields<'a> {
    ServerHelloFields {
        protocol_min: hello.protocol_min,
        protocol_max: hello.protocol_max,
        capabilities: caps,
        node_name: &hello.node_name,
        private_mode: hello.private_mode,
        server_pubkey: &hello.server_pubkey,
        challenge: &hello.challenge,
    }
}

async fn start_handshake(
    state: &State,
    binding: [u8; 32],
) -> (
    tokio::task::JoinHandle<anyhow::Result<session::Session>>,
    tokio::io::DuplexStream,
) {
    let (mut server, peer) = tokio::io::duplex(65536);
    let state = state.clone();
    let task = tokio::spawn(async move {
        let mut seq = 0;
        handshake::run(
            &mut server,
            "127.0.0.1:1".parse().unwrap(),
            &state,
            &mut seq,
            &binding,
        )
        .await
    });
    (task, peer)
}

fn client_auth_for(
    hello: &ServerHello,
    binding: &[u8],
    version: u32,
    caps: &[Capability],
    key: &SigningKey,
    proof: Vec<u8>,
) -> ClientAuth {
    let pubkey = key.verifying_key().to_bytes();
    let fields = ClientAuthFields {
        protocol_version: version,
        capabilities: caps,
        client_pubkey: &pubkey,
        nickname: "v5-tester",
        account_proof: &proof,
    };
    let transcript = client_transcript(
        binding,
        &hello.server_pubkey,
        &hello.challenge,
        &hello.signature,
        &fields,
    );
    ClientAuth {
        protocol_version: version,
        capabilities: caps.iter().map(|c| *c as i32).collect(),
        client_pubkey: pubkey.to_vec(),
        nickname: "v5-tester".into(),
        account_proof: proof,
        signature: key.sign(&transcript).to_bytes().to_vec(),
    }
}

#[tokio::test]
async fn server_hello_signature_covers_capabilities() {
    let state = state().await;
    let binding = [7u8; 32];
    let (task, mut peer) = start_handshake(&state, binding).await;
    let (frame, body) = read_hello(&mut peer).await;
    assert_eq!(frame.request_id, 0);
    let server_frame::Body::ServerHello(hello) = body else {
        panic!("expected ServerHello");
    };
    assert_eq!(hello.protocol_min, 5);
    assert_eq!(hello.protocol_max, 5);
    let caps: Vec<Capability> = hello
        .capabilities
        .iter()
        .map(|c| Capability::try_from(*c).unwrap())
        .collect();
    let verifying =
        VerifyingKey::from_bytes(hello.server_pubkey.as_slice().try_into().unwrap()).unwrap();
    let sig = ed25519_dalek::Signature::from_slice(&hello.signature).unwrap();
    verifying
        .verify_strict(
            &server_transcript(&binding, &hello_fields(&hello, &caps)),
            &sig,
        )
        .unwrap();
    let mut changed = caps.clone();
    changed.push(Capability::LivekitVoice);
    assert!(
        verifying
            .verify_strict(
                &server_transcript(&binding, &hello_fields(&hello, &changed)),
                &sig,
            )
            .is_err(),
        "modified capabilities must not verify"
    );
    drop(peer);
    let _ = task.await;
}

#[tokio::test]
async fn client_auth_signed_for_connection_a_fails_on_connection_b() {
    let state = state().await;
    let (task, mut peer) = start_handshake(&state, [2u8; 32]).await;
    let (_, body) = read_hello(&mut peer).await;
    let server_frame::Body::ServerHello(hello) = body else {
        panic!("expected ServerHello");
    };
    let key = SigningKey::generate(&mut rand::rng());
    let auth = client_auth_for(&hello, &[1u8; 32], 5, &[], &key, Vec::new());
    io::send_client_frame(
        &mut peer,
        &ClientFrame {
            request_id: 1,
            body: Some(client_frame::Body::ClientAuth(auth)),
        },
    )
    .await
    .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 1);
    let Some(server_frame::Body::Error(error)) = frame.body else {
        panic!("expected Error");
    };
    assert_eq!(
        v5::codes::error_code_or_internal(error.code),
        v5::ErrorCode::AuthFailed
    );
    let _ = task.await.unwrap();
}

#[tokio::test]
async fn old_protocol_version_gets_unsupported_with_range() {
    let state = state().await;
    let binding = [4u8; 32];
    let (task, mut peer) = start_handshake(&state, binding).await;
    let (_, body) = read_hello(&mut peer).await;
    let server_frame::Body::ServerHello(hello) = body else {
        panic!("expected ServerHello");
    };
    let key = SigningKey::generate(&mut rand::rng());
    let auth = client_auth_for(&hello, &binding, 4, &[], &key, Vec::new());
    io::send_client_frame(
        &mut peer,
        &ClientFrame {
            request_id: 1,
            body: Some(client_frame::Body::ClientAuth(auth)),
        },
    )
    .await
    .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 1);
    let Some(server_frame::Body::Error(error)) = frame.body else {
        panic!("expected Error");
    };
    assert_eq!(
        v5::codes::error_code_or_internal(error.code),
        v5::ErrorCode::UnsupportedVersion
    );
    assert_eq!(error.protocol_min, 5);
    assert_eq!(error.protocol_max, 5);
    assert!(task.await.unwrap().is_err());
}

#[allow(clippy::panic, reason = "test helper asserts the protocol shape")]
async fn malformed_auth_gets_invalid_request(mutate: impl FnOnce(&mut ClientAuth)) {
    let state = state().await;
    let binding = [6u8; 32];
    let (task, mut peer) = start_handshake(&state, binding).await;
    let (_, body) = read_hello(&mut peer).await;
    let server_frame::Body::ServerHello(hello) = body else {
        panic!("expected ServerHello");
    };
    let key = SigningKey::generate(&mut rand::rng());
    let mut auth = client_auth_for(&hello, &binding, 5, &[], &key, Vec::new());
    mutate(&mut auth);
    io::send_client_frame(
        &mut peer,
        &ClientFrame {
            request_id: 9,
            body: Some(client_frame::Body::ClientAuth(auth)),
        },
    )
    .await
    .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 9);
    let Some(server_frame::Body::Error(error)) = frame.body else {
        panic!("expected Error");
    };
    assert_eq!(
        v5::codes::error_code_or_internal(error.code),
        v5::ErrorCode::InvalidRequest
    );
    assert!(task.await.unwrap().is_err());
}

#[tokio::test]
async fn wrong_length_public_key_gets_invalid_request() {
    malformed_auth_gets_invalid_request(|auth| auth.client_pubkey.truncate(31)).await;
}

#[tokio::test]
async fn wrong_length_signature_gets_invalid_request() {
    malformed_auth_gets_invalid_request(|auth| auth.signature.truncate(10)).await;
}
