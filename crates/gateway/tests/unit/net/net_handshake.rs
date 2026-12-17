use super::{LNEX_VERSION, PROTOCOL_MAX, PROTOCOL_MIN, State, io, run, session};
use std::sync::{Arc, atomic::AtomicUsize};
use tokio::io::DuplexStream;
use vnox_proto::v5::{
    self, Capability, ClientAuth, ClientFrame, ServerHello,
    client_frame::Body as ClientBody,
    server_frame::Body as ServerBody,
    transcript::{ClientAuthFields, ServerHelloFields, client_transcript, server_transcript},
};

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};

async fn state() -> State {
    let storage = crate::domain::storage::Storage::connect_sqlite(":memory:")
        .await
        .unwrap();
    let mut config: crate::domain::config::Config =
        toml::from_str(include_str!("../../../../../dev/config.toml")).unwrap();
    config.gateway.central_account = Some(crate::domain::account::tests::trust());
    let dir = std::env::temp_dir().join(format!("vnox-hs-test-{}", uuid::Uuid::new_v4()));
    let identity =
        crate::bootstrap::server_identity::ServerIdentity::load_or_generate(&dir).unwrap();
    let _ = std::fs::remove_dir_all(dir);
    let (broadcast, _) = tokio::sync::broadcast::channel(16);
    State::new(
        session::new_store(),
        crate::domain::channels::new_store(),
        Arc::new(storage),
        Arc::new(config),
        Arc::new(identity),
        broadcast,
        crate::admin::metrics::Metrics::new(),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        None,
    )
}

fn offered_caps() -> Vec<Capability> {
    vec![
        Capability::LiveProfiles,
        Capability::NodeSettings,
        Capability::ChannelStructure,
        Capability::Forums,
        Capability::DeviceDelivery,
    ]
}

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

/// Minimal client: reads ServerHello, signs ClientAuth over `client_binding`, sends it.
async fn client_auth(
    peer: &mut DuplexStream,
    client_binding: &[u8],
    version: u32,
    caps: &[Capability],
) -> ServerHello {
    let frame = io::read_server_frame(peer).await.unwrap();
    assert_eq!(frame.request_id, 0);
    let Some(ServerBody::ServerHello(hello)) = frame.body else {
        panic!("expected ServerHello");
    };
    let key = SigningKey::generate(&mut rand::rng());
    let pubkey = key.verifying_key().to_bytes();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let proof = crate::domain::account::tests::proof(&pubkey, now);
    let fields = ClientAuthFields {
        protocol_version: version,
        capabilities: caps,
        client_pubkey: &pubkey,
        nickname: "tester",
        account_proof: &proof,
    };
    let transcript = client_transcript(
        client_binding,
        &hello.server_pubkey,
        &hello.challenge,
        &hello.signature,
        &fields,
    );
    let auth = ClientAuth {
        protocol_version: version,
        capabilities: caps.iter().map(|c| *c as i32).collect(),
        client_pubkey: pubkey.to_vec(),
        nickname: "tester".into(),
        account_proof: proof,
        signature: key.sign(&transcript).to_bytes().to_vec(),
    };
    io::send_client_frame(
        peer,
        &ClientFrame {
            request_id: 1,
            body: Some(ClientBody::ClientAuth(auth)),
        },
    )
    .await
    .unwrap();
    hello
}

async fn handshake(
    server_binding: &[u8],
    client_binding: &[u8],
    version: u32,
) -> (anyhow::Result<session::Session>, v5::Error) {
    let state = state().await;
    let (mut server, mut peer) = tokio::io::duplex(65536);
    let server_binding = server_binding.to_vec();
    let task = tokio::spawn(async move {
        let mut seq = 0;
        run(
            &mut server,
            "127.0.0.1:1".parse().unwrap(),
            &state,
            &mut seq,
            &server_binding,
        )
        .await
    });
    client_auth(&mut peer, client_binding, version, &offered_caps()).await;
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 1);
    let error = match frame.body {
        Some(ServerBody::Error(error)) => error,
        Some(ServerBody::Session(_)) => v5::Error::default(),
        other => panic!("unexpected handshake response: {other:?}"),
    };
    (task.await.unwrap(), error)
}

#[tokio::test]
async fn node_admin_session_capability_uses_verified_central_account_on_each_device() {
    for listed in [false, true] {
        let mut state = state().await;
        Arc::get_mut(&mut state.config)
            .unwrap()
            .gateway
            .admin_account_ids = vec![if listed {
            "c3ebd30f-6bb4-4c31-9016-bec57e986c93".into()
        } else {
            uuid::Uuid::new_v4().to_string()
        }];
        let mut devices = Vec::new();
        for _ in 0..2 {
            let (mut server, mut peer) = tokio::io::duplex(65536);
            let shared = state.clone();
            let task = tokio::spawn(async move {
                run(
                    &mut server,
                    "127.0.0.1:1".parse().unwrap(),
                    &shared,
                    &mut 0,
                    &[9; 32],
                )
                .await
                .unwrap()
            });
            client_auth(&mut peer, &[9; 32], PROTOCOL_MIN, &offered_caps()).await;
            let frame = io::read_server_frame(&mut peer).await.unwrap();
            assert_eq!(frame.request_id, 1);
            let Some(ServerBody::Session(sess)) = frame.body else {
                panic!("expected Session");
            };
            assert_eq!(sess.node_admin, listed);
            let caps: Vec<Capability> = sess
                .capabilities
                .iter()
                .map(|c| Capability::try_from(*c).unwrap())
                .collect();
            for cap in offered_caps() {
                assert!(caps.contains(&cap), "missing negotiated capability {cap:?}");
            }
            assert!(!caps.contains(&Capability::LivekitVoice));
            let admitted = task.await.unwrap();
            assert_eq!(admitted.account_id, "c3ebd30f-6bb4-4c31-9016-bec57e986c93");
            assert!(admitted.capabilities.contains(&Capability::NodeSettings));
            assert!(!admitted.capabilities.contains(&Capability::LivekitVoice));
            devices.push(admitted.user_id);
        }
        assert_ne!(
            devices[0], devices[1],
            "two different devices of the same admitted account"
        );
    }
}

#[tokio::test]
async fn signature_for_the_same_channel_binding_is_accepted() {
    let (result, _) = handshake(&[9; 32], &[9; 32], PROTOCOL_MIN).await;
    result.unwrap();
}

#[tokio::test]
async fn client_signature_cannot_be_replayed_on_another_connection() {
    // The CLIENT_AUTH was signed for TLS connection A (binding [1;32]) but arrives on B ([2;32]).
    let (result, error) = handshake(&[2; 32], &[1; 32], PROTOCOL_MIN).await;
    assert!(result.is_err());
    assert_eq!(
        v5::codes::error_code_or_internal(error.code),
        v5::ErrorCode::AuthFailed
    );
}

#[tokio::test]
async fn old_protocol_version_is_rejected_with_explicit_error() {
    let (result, error) = handshake(&[3; 32], &[3; 32], 4).await;
    assert!(result.is_err());
    assert_eq!(
        v5::codes::error_code_or_internal(error.code),
        v5::ErrorCode::UnsupportedVersion
    );
    assert_eq!(error.protocol_min, PROTOCOL_MIN);
    assert_eq!(error.protocol_max, PROTOCOL_MAX);
    assert!(error.message.contains("5"));
}

#[tokio::test]
async fn server_hello_signature_is_bound_to_the_connection() {
    let state = state().await;
    let verifying = VerifyingKey::from_bytes(
        &hex::decode(state.server_identity.pubkey_hex())
            .unwrap()
            .try_into()
            .unwrap(),
    )
    .unwrap();
    let (mut server, mut peer) = tokio::io::duplex(65536);
    tokio::spawn(async move {
        let mut seq = 0;
        let _ = run(
            &mut server,
            "127.0.0.1:1".parse().unwrap(),
            &state,
            &mut seq,
            &[5; 32],
        )
        .await;
    });
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    let Some(ServerBody::ServerHello(hello)) = frame.body else {
        panic!("expected ServerHello");
    };
    assert_eq!(hello.protocol_min, PROTOCOL_MIN);
    assert_eq!(hello.protocol_max, PROTOCOL_MAX);
    assert_eq!(LNEX_VERSION, "v5");
    let caps: Vec<Capability> = hello
        .capabilities
        .iter()
        .map(|c| Capability::try_from(*c).unwrap())
        .collect();
    let signature = ed25519_dalek::Signature::from_slice(&hello.signature).unwrap();
    let fields = hello_fields(&hello, &caps);
    verifying
        .verify_strict(&server_transcript(&[5; 32], &fields), &signature)
        .unwrap();
    assert!(
        verifying
            .verify_strict(&server_transcript(&[6; 32], &fields), &signature)
            .is_err(),
        "a relay with a different TLS session cannot reuse the server HELLO"
    );
}
