#[path = "../phase1_handler_support/mod.rs"]
mod phase1_handler_support;

use phase1_handler_support::{Wire, admit, close_state, d_ok, db, registration, state};
use prost::Message;
use vnox_gateway::{
    domain::{session, storage::Storage},
    net::state::State,
    proto::*,
};

// Independent wire view pins the additive tag without requiring generated-field
// access, so missing server support fails at runtime in the initial red run.
#[derive(Clone, PartialEq, Message)]
struct PublicDmStartResponse {
    #[prost(string, tag = "1")]
    dm_id: String,
    #[prost(string, tag = "2")]
    other_user_id: String,
    #[prost(string, tag = "3")]
    other_nickname: String,
    #[prost(message, repeated, tag = "4")]
    messages: Vec<v5::DmMessage>,
    #[prost(uint32, tag = "5")]
    unread_count: u32,
    #[prost(string, tag = "6")]
    other_account_id: String,
}

#[allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test fixtures use assertions and shared helpers"
)] // Fixture helper; matches phase1_handler_support.
async fn start(s: &State, sid: &str, target: &str) -> PublicDmStartResponse {
    let frame = Wire::new()
        .call_v5(
            s,
            sid,
            v5::ClientFrame {
                request_id: 1,
                body: Some(v5::client_frame::Body::StartDm(v5::StartDm {
                    target_user_id: target.into(),
                })),
            },
        )
        .await;
    let Some(v5::server_frame::Body::StartDmResult(result)) = frame.body else {
        panic!("expected StartDmResult");
    };
    let bytes = result.encode_to_vec();
    let reply = PublicDmStartResponse::decode(bytes.as_slice()).unwrap();
    assert_eq!(
        reply.encode_to_vec(),
        bytes,
        "only documented public fields"
    );
    reply
}

#[test]
fn dm_result_without_tag6_defaults_to_unresolved() {
    // Existing tags 1 and 2 only: dm_id="dm", other_user_id="peer".
    let bytes = b"\x0a\x02dm\x12\x04peer";
    let reply = v5::StartDmResult::decode(bytes.as_slice()).unwrap();
    assert_eq!(reply.dm_id, "dm");
    assert_eq!(reply.other_user_id, "peer");
    let public = PublicDmStartResponse::decode(reply.encode_to_vec().as_slice()).unwrap();
    assert!(public.other_account_id.is_empty());
}

#[test]
fn dm_response_preserves_account_uuid_at_tag6() {
    let account = "12345678-1234-4234-8234-123456789abc";
    let bytes = PublicDmStartResponse {
        dm_id: "dm".into(),
        other_account_id: account.into(),
        ..Default::default()
    }
    .encode_to_vec();
    let generated = v5::StartDmResult::decode(bytes.as_slice()).unwrap();
    let roundtrip = PublicDmStartResponse::decode(generated.encode_to_vec().as_slice()).unwrap();
    assert_eq!(roundtrip.other_account_id, account);
}

#[allow(
    clippy::unwrap_used,
    reason = "test fixtures use assertions and shared helpers"
)] // Fixture helper; matches phase1_handler_support.
async fn registered_peer(online: bool) {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let caller = db::actor(&db::account(), 1);
    let peer = db::actor(&db::account(), 2);
    let sid = admit(&s, &caller).await;
    let peer_sid = admit(&s, &peer).await;
    let mut wire = Wire::new();
    wire.features(&s, &peer_sid, true).await;
    d_ok(wire.device(&s, &peer_sid, &registration(), true).await);
    s.storage
        .upsert_user(&peer.device_id, "peer nickname")
        .await
        .unwrap();
    if !online {
        session::remove(&s.sessions, &peer_sid).await;
    }
    let reply = start(&s, &sid, &peer.device_id).await;
    assert_eq!(reply.other_user_id, peer.device_id);
    assert_eq!(reply.other_account_id, peer.account_id);
    assert_eq!(reply.other_nickname, "peer nickname");
    assert!(reply.messages.is_empty());
    assert_eq!(reply.unread_count, 0);
    let again = start(&s, &sid, &peer.device_id).await;
    assert_eq!(again, reply, "existing membership and DM ID are stable");
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM direct_messages").await,
        1
    );
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn registered_online_peer_returns_verified_account() {
    registered_peer(true).await;
}

#[tokio::test]
async fn registered_offline_peer_returns_verified_account() {
    registered_peer(false).await;
}

#[tokio::test]
async fn unknown_and_unregistered_peers_never_infer_account_from_target_or_session() {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let caller = db::actor(&db::account(), 1);
    let unregistered = db::actor(&db::account(), 2);
    let sid = admit(&s, &caller).await;
    admit(&s, &unregistered).await;
    // A nickname that looks like an account and an admitted online session are
    // deliberately insufficient without durable Phase 1 registration.
    s.storage
        .upsert_user(&unregistered.device_id, &unregistered.account_id)
        .await
        .unwrap();
    for target in [
        &unregistered.device_id,
        &format!("{:064x}", 3),
        &db::account(),
    ] {
        let reply = start(&s, &sid, target).await;
        assert_eq!(reply.other_user_id, *target);
        assert!(reply.other_account_id.is_empty());
    }
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_devices").await,
        0
    );
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn registered_account_binding_survives_storage_and_gateway_reopen() {
    let (storage, path) = db::database().await;
    let peer = db::actor(&db::account(), 2);
    db::register(&storage, &peer).await;
    db::close(storage).await;

    let s = state(Storage::connect_sqlite(&path).await.unwrap()).await;
    let caller = db::actor(&db::account(), 1);
    let sid = admit(&s, &caller).await;
    assert_eq!(s.sessions.read().await.len(), 1, "peer remains offline");
    let reply = start(&s, &sid, &peer.device_id).await;
    assert_eq!(reply.other_account_id, peer.account_id);
    assert_ne!(reply.other_account_id, peer.device_id);
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn blocked_registered_peer_forbids_response_and_dm_creation() {
    let (storage, path) = db::database().await;
    let caller = db::actor(&db::account(), 1);
    let peer = db::actor(&db::account(), 2);
    db::register(&storage, &peer).await;
    storage
        .block_user(&peer.device_id, &caller.device_id)
        .await
        .unwrap();
    let s = state(storage).await;
    let sid = admit(&s, &caller).await;
    let (mut server, mut peer_stream) = tokio::io::duplex(4096);
    let mut seq = 0;
    let mut outbound = vnox_gateway::net::outbound::SessionSink::new(&mut server, &mut seq);
    outbound.set_request_id(17);
    let mut ctx = vnox_gateway::handler::Ctx {
        outbound: &mut outbound,
        state: &s,
    };
    vnox_gateway::handler::social::handle(
        &mut ctx,
        &sid,
        v5::client_frame::Body::StartDm(v5::StartDm {
            target_user_id: peer.device_id,
        }),
    )
    .await
    .unwrap();
    let frame = vnox_gateway::net::io::read_server_frame(&mut peer_stream)
        .await
        .unwrap();
    let Some(vnox_gateway::proto::v5::server_frame::Body::Error(error)) = frame.body else {
        panic!("expected v5 error");
    };
    assert_eq!(
        error.code,
        vnox_gateway::proto::v5::ErrorCode::Forbidden as i32
    );
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM direct_messages").await,
        0
    );
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn account_metadata_does_not_expose_crypto_state_or_change_existing_history() {
    let (storage, path) = db::database().await;
    let caller = db::actor(&db::account(), 1);
    let peer = db::actor(&db::account(), 2);
    db::register(&storage, &peer).await;
    db::publish(&storage, &peer, 1, 2).await;
    storage
        .phase1_blob(&peer, &db::blob("olm-state", 64))
        .await
        .unwrap();
    let (dm_id, _) = storage
        .find_or_create_dm(&caller.device_id, &peer.device_id)
        .await
        .unwrap();
    let message = storage
        .save_dm_message(&dm_id, &peer.device_id, "existing history")
        .await
        .unwrap();
    // The fixture's device 1 sorts before device 2, so each participant has a
    // distinct nonzero unread count, independent of message-send behavior.
    db::sql(
        &storage,
        "UPDATE direct_messages SET unread_count_1=3,unread_count_2=7",
    )
    .await;
    let s = state(storage).await;
    let sid = admit(&s, &caller).await;
    let peer_sid = admit(&s, &peer).await;
    let reply = start(&s, &sid, &peer.device_id).await;
    assert_eq!(
        reply,
        PublicDmStartResponse {
            dm_id: dm_id.clone(),
            other_user_id: peer.device_id.clone(),
            other_nickname: peer.device_id[..8].into(),
            messages: vec![message],
            unread_count: 3,
            other_account_id: peer.account_id,
        }
    );
    for _ in 0..2 {
        for (participant, target, unread) in [
            (&sid, &peer.device_id, 3),
            (&peer_sid, &caller.device_id, 7),
        ] {
            let repeated = start(&s, participant, target).await;
            assert_eq!(repeated.dm_id, dm_id);
            assert_eq!(repeated.unread_count, unread);
            assert_eq!(
                db::scalar(&s.storage, "SELECT unread_count_1 FROM direct_messages").await,
                3
            );
            assert_eq!(
                db::scalar(&s.storage, "SELECT unread_count_2 FROM direct_messages").await,
                7
            );
        }
    }
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_prekeys").await,
        2
    );
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_blobs").await,
        1
    );
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}
