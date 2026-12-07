use super::{
    AuthPayload, HelloPayload, LNEX_VERSION, PacketId, SessionPayload, State,
    client_auth_transcript, io, proto, run, server_hello_transcript, session, to_payload,
};

use ed25519_dalek::{Signer, SigningKey};
use std::sync::{Arc, atomic::AtomicUsize};
use tokio::io::{AsyncWriteExt, DuplexStream};

mod legacy_wire {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/unit/phase1/phase1_legacy_wire.rs"
    ));
}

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

/// Minimal client: reads HELLO, signs AUTH over `client_binding`, sends it.
async fn client_auth(
    peer: &mut DuplexStream,
    client_binding: &[u8],
    version: &str,
) -> HelloPayload {
    let (hdr, payload) = io::read_packet(peer).await.unwrap();
    assert_eq!(hdr.packet_id, PacketId::Hello as u16);
    let hello = HelloPayload::decode(payload.as_slice()).unwrap();
    let key = SigningKey::generate(&mut rand::rng());
    let mut auth = legacy_wire::LegacyAuth {
        client_pubkey: key.verifying_key().to_bytes().to_vec(),
        nickname: "tester".into(),
        lnex_version: version.into(),
        signature: Vec::new(),
        account_proof: crate::domain::account::tests::proof(
            &key.verifying_key().to_bytes(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64,
        ),
    };
    let transcript = client_auth_transcript(client_binding, &payload, &auth.encode_to_vec());
    auth.signature = key.sign(&transcript).to_bytes().to_vec();
    assert_eq!(
        AuthPayload::decode(auth.encode_to_vec().as_slice())
            .unwrap()
            .encode_to_vec(),
        auth.encode_to_vec()
    );
    let mut seq = 0;
    io::send_packet(peer, PacketId::Auth, &mut seq, &to_payload(&auth))
        .await
        .unwrap();
    hello
}

async fn handshake(
    server_binding: &[u8],
    client_binding: &[u8],
    version: &str,
) -> (Result<session::Session>, proto::ErrorPayload) {
    let state = state().await;
    let (mut server, mut peer) = tokio::io::duplex(65536);
    let server_binding = server_binding.to_vec();
    let task = tokio::spawn(async move {
        let mut seq = 0;
        let result = run(
            &mut server,
            "127.0.0.1:1".parse().unwrap(),
            &state,
            &mut seq,
            &server_binding,
        )
        .await;
        let _ = server.shutdown().await;
        result
    });
    client_auth(&mut peer, client_binding, version).await;
    let (hdr, payload) = io::read_packet(&mut peer).await.unwrap();
    let error = if hdr.packet_id == PacketId::Error as u16 {
        proto::ErrorPayload::decode(payload.as_slice()).unwrap()
    } else {
        assert_eq!(hdr.packet_id, PacketId::Session as u16);
        proto::ErrorPayload::default()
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
            client_auth(&mut peer, &[9; 32], LNEX_VERSION).await;
            let (header, payload) = io::read_packet(&mut peer).await.unwrap();
            assert_eq!(header.packet_id, PacketId::Session as u16);
            assert_eq!(
                SessionPayload::decode(payload.as_slice())
                    .unwrap()
                    .node_admin,
                listed
            );
            assert!(
                SessionPayload::decode(payload.as_slice())
                    .unwrap()
                    .live_profiles
            );
            assert!(
                SessionPayload::decode(payload.as_slice())
                    .unwrap()
                    .lnex_phase1
            );
            let old = legacy_wire::LegacySession::decode(payload.as_slice()).unwrap();
            let new = SessionPayload::decode(payload.as_slice()).unwrap();
            assert_eq!(old.session_id, new.session_id);
            assert_eq!(old.token, new.token);
            assert_eq!(old.expires_at, new.expires_at);
            assert!(old.live_profiles && old.node_settings && old.channel_structure && old.forums);
            assert!(
                !SessionPayload::decode(old.encode_to_vec().as_slice())
                    .unwrap()
                    .lnex_phase1
            );
            let admitted = task.await.unwrap();
            assert_eq!(admitted.account_id, "c3ebd30f-6bb4-4c31-9016-bec57e986c93");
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
    let (result, _) = handshake(&[9; 32], &[9; 32], LNEX_VERSION).await;
    result.unwrap();
}

#[tokio::test]
async fn client_signature_cannot_be_replayed_on_another_connection() {
    // The AUTH was signed for TLS connection A (binding [1;32]) but arrives on B ([2;32]).
    let (result, error) = handshake(&[2; 32], &[1; 32], LNEX_VERSION).await;
    assert!(result.is_err());
    assert_eq!(error.code, proto::ErrorCode::AuthFailed as u32);
}

#[tokio::test]
async fn old_protocol_version_is_rejected_with_explicit_error() {
    let (result, error) = handshake(&[3; 32], &[3; 32], "v2").await;
    assert!(result.is_err());
    assert_eq!(error.code, proto::ErrorCode::VersionMismatch as u32);
    assert!(error.message.contains("v4"));
}

#[tokio::test]
async fn server_hello_signature_is_bound_to_the_connection() {
    let state = state().await;
    let verifying = ed25519_dalek::VerifyingKey::from_bytes(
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
    let (_, payload) = io::read_packet(&mut peer).await.unwrap();
    let mut hello = HelloPayload::decode(payload.as_slice()).unwrap();
    let signature = ed25519_dalek::Signature::from_slice(&hello.server_signature).unwrap();
    hello.server_signature.clear();
    let unsigned = hello.encode_to_vec();
    verifying
        .verify_strict(&server_hello_transcript(&[5; 32], &unsigned), &signature)
        .unwrap();
    assert!(
        verifying
            .verify_strict(&server_hello_transcript(&[6; 32], &unsigned), &signature)
            .is_err(),
        "a relay with a different TLS session cannot reuse the server HELLO"
    );
}
use super::Result;
use prost::Message;
