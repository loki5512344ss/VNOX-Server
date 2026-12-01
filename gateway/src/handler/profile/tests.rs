use crate::domain::channels;
use crate::handler::{Ctx, deliver::deliver_frame, dispatch};
use prost::Message;
use std::sync::{Arc, atomic::AtomicUsize};

async fn fixture() -> (
    State,
    String,
    String,
    String,
    tokio::sync::broadcast::Receiver<String>,
) {
    let storage = crate::domain::storage::Storage::connect_sqlite(":memory:")
        .await
        .unwrap();
    let mut config: crate::domain::config::Config =
        toml::from_str(include_str!("../../../../dev/config.toml")).unwrap();
    config.gateway.central_account = Some(account::tests::trust());
    let dir = std::env::temp_dir().join(format!("vnox-profile-{}", uuid::Uuid::new_v4()));
    let identity =
        crate::bootstrap::server_identity::ServerIdentity::load_or_generate(&dir).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    let (broadcast, _) = tokio::sync::broadcast::channel(128);
    let (voice, voice_rx) = tokio::sync::broadcast::channel(32);
    let state = State::new(
        session::new_store(),
        channels::new_store(),
        Arc::new(storage),
        Arc::new(config),
        Arc::new(identity),
        broadcast,
        crate::admin::metrics::Metrics::new(),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        Some(voice),
    );
    let a = session::create(&state.sessions, hex::encode([9; 32]), "Old Name".into()).await;
    let b = session::create(&state.sessions, hex::encode([8; 32]), "Peer".into()).await;
    let hidden = session::create(&state.sessions, hex::encode([7; 32]), "Hidden".into()).await;
    for sid in [&a.session_id, &b.session_id] {
        channels::join(&state.channels, "general", sid).await;
        state
            .sessions
            .write()
            .await
            .get_mut(sid)
            .unwrap()
            .channel_id = Some("general".into());
    }
    let now = now();
    let mut sessions = state.sessions.write().await;
    let a = sessions.get_mut(&a.session_id).unwrap();
    a.account_id = "c3ebd30f-6bb4-4c31-9016-bec57e986c93".into();
    a.avatar_url = "/v1/avatars/old".into();
    a.profile_issued_at = now - 30;
    let a = a.session_id.clone();
    drop(sessions);
    (state, a, b.session_id, hidden.session_id, voice_rx)
}
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}
fn proof(key: &[u8; 32], issued: i64, name: &str, avatar: &str) -> Vec<u8> {
    let mut claims = account::tests::claims(key, issued);
    claims["display_name"] = serde_json::json!(name);
    claims["avatar_url"] = serde_json::json!(avatar);
    account::tests::sign(claims)
}
fn packet(msg: &BroadcastMsg) -> PacketId {
    PacketId::from_u16(
        crate::proto::PacketHeader::from_bytes(msg.data[..12].try_into().unwrap()).packet_id,
    )
    .unwrap()
}

#[tokio::test]
async fn two_clients_receive_signed_profile_before_chat_and_voice_rejoin_without_membership_changes()
 {
    let (state, a, b, hidden, mut voice_rx) = fixture().await;
    let (mut a_socket, mut a_client) = tokio::io::duplex(65536);
    let (mut b_socket, mut b_client) = tokio::io::duplex(65536);
    let mut a_seq = 0;
    let mut b_seq = 0;
    crate::handler::channel::join(
        &mut a_socket,
        &mut a_seq,
        &a,
        "voice",
        &state,
        "127.0.0.1:1".parse().unwrap(),
    )
    .await
    .unwrap();
    for _ in 0..2 {
        io::read_packet(&mut a_client).await.unwrap();
    }
    assert!(voice_rx.try_recv().unwrap().contains("join"));
    channels::join(&state.channels, "voice", &b).await;
    state
        .sessions
        .write()
        .await
        .get_mut(&b)
        .unwrap()
        .voice_channel_id = Some("voice".into());
    let before = channels::members(&state.channels, "general").await;
    let mut events = state.broadcast.subscribe();
    let fresh = proof(&[9; 32], now() - 1, "New Name", "/v1/avatars/new");
    let mut ctx = Ctx {
        stream: &mut a_socket,
        seq: &mut a_seq,
        state: &state,
    };
    dispatch(
        &mut ctx,
        &a,
        PacketId::ProfileUpdate,
        &to_payload(&ProfileUpdate {
            account_proof: fresh,
        }),
        "127.0.0.1:1".parse().unwrap(),
    )
    .await
    .unwrap();
    dispatch(
        &mut ctx,
        &a,
        PacketId::ChatMessage,
        &to_payload(&proto::ChatMessage {
            message_id: uuid::Uuid::new_v4().to_string(),
            channel_id: "general".into(),
            content: "fresh profile message".into(),
            ..Default::default()
        }),
        "127.0.0.1:1".parse().unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(channels::members(&state.channels, "general").await, before);
    assert_eq!(
        state.sessions.read().await[&a].voice_channel_id.as_deref(),
        Some("voice")
    );
    assert!(
        voice_rx.try_recv().is_err(),
        "profile update must not issue/revoke voice credentials"
    );
    let mut received = Vec::new();
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(
            packet(&event),
            PacketId::UserJoin | PacketId::UserLeave | PacketId::Disconnect
        ));
        assert!(
            !may_deliver(&state, &hidden, &event.data[12..]).await
                || packet(&event) != PacketId::ProfileUpdated
        );
        deliver_frame(&mut b_socket, &mut b_seq, &b, &event, &state)
            .await
            .unwrap();
        received.push(packet(&event));
    }
    assert_eq!(received.last(), Some(&PacketId::ChatMessage));
    assert_eq!(
        received
            .iter()
            .filter(|packet| **packet == PacketId::ProfileUpdated)
            .count(),
        2
    );
    for _ in 0..2 {
        let (header, payload) = io::read_packet(&mut b_client).await.unwrap();
        assert_eq!(header.packet_id, PacketId::ProfileUpdated as u16);
        let profile = ProfileUpdated::decode(payload.as_slice()).unwrap();
        assert_eq!(profile.nickname, "New Name");
        assert_eq!(profile.avatar_url, "/v1/avatars/new");
        assert_eq!(profile.user_id, hex::encode([9; 32]));
    }
    assert_eq!(
        io::read_packet(&mut b_client).await.unwrap().0.packet_id,
        PacketId::ChatMessage as u16
    );
    crate::handler::channel::leave(&mut a_socket, &mut a_seq, &a, "voice", &state)
        .await
        .unwrap();
    while events.try_recv().is_ok() {}
    apply(
        &state,
        &a,
        &proof(&[9; 32], now(), "Newest Name", "/v1/avatars/newest"),
    )
    .await
    .unwrap();
    crate::handler::channel::join(
        &mut a_socket,
        &mut a_seq,
        &a,
        "voice",
        &state,
        "127.0.0.1:1".parse().unwrap(),
    )
    .await
    .unwrap();
    let (_, snapshot) = io::read_packet(&mut a_client).await.unwrap();
    let snapshot = proto::ChannelState::decode(snapshot.as_slice()).unwrap();
    assert_eq!(snapshot.members.len(), 2);
    assert_eq!(
        snapshot
            .members
            .iter()
            .find(|m| m.user_id == hex::encode([9; 32]))
            .unwrap()
            .nickname,
        "Newest Name"
    );
    assert_eq!(
        io::read_packet(&mut a_client).await.unwrap().0.packet_id,
        PacketId::VoiceSession as u16
    );
    let join = std::iter::from_fn(|| events.try_recv().ok())
        .find(|e| packet(e) == PacketId::UserJoin)
        .unwrap();
    let join = proto::UserJoin::decode(&join.data[12..]).unwrap();
    assert_eq!(join.nickname, "Newest Name");
    assert_eq!(join.avatar_url, "/v1/avatars/newest");
    assert_eq!(state.sessions.read().await.len(), 3);
    assert_eq!(
        state.sessions.read().await[&a].user_id,
        hex::encode([9; 32])
    );
}

#[tokio::test]
async fn forged_wrong_account_device_expired_and_older_profiles_cannot_downgrade_or_escape_visibility()
 {
    let (state, a, b, hidden, _voice) = fixture().await;
    let mut events = state.broadcast.subscribe();
    let accepted = proof(&[9; 32], now() - 1, "New Name", "/v1/avatars/new");
    apply(&state, &a, &accepted).await.unwrap();
    let event = events.try_recv().unwrap();
    assert!(may_deliver(&state, &b, &event.data[12..]).await);
    assert!(!may_deliver(&state, &hidden, &event.data[12..]).await);
    state.sessions.write().await.get_mut(&b).unwrap().channel_id = None;
    assert!(
        !may_deliver(&state, &b, &event.data[12..]).await,
        "queued event after access revocation is hidden"
    );
    let mut claims = account::tests::claims(&[9; 32], now());
    claims["subject"] = serde_json::json!(uuid::Uuid::new_v4().to_string());
    claims["display_name"] = serde_json::json!("Other");
    claims["avatar_url"] = serde_json::json!("/v1/avatars/other");
    let mut forged = accepted.clone();
    *forged.last_mut().unwrap() = b'!';
    for invalid in [
        account::tests::sign(claims),
        proof(&[8; 32], now(), "Other", "/v1/avatars/other"),
        proof(&[9; 32], now() - 1000, "Expired", "/v1/avatars/old"),
        forged,
    ] {
        assert!(apply(&state, &a, &invalid).await.is_err());
    }
    apply(
        &state,
        &a,
        &proof(&[9; 32], now() - 10, "Old Name", "/v1/avatars/old"),
    )
    .await
    .unwrap();
    assert_eq!(state.sessions.read().await[&a].nickname, "New Name");
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn account_devices_share_only_metadata_and_older_other_device_proof_does_not_revert_it() {
    let (state, a, _b, _hidden, _voice) = fixture().await;
    let second = session::create(&state.sessions, hex::encode([10; 32]), "Old Name".into()).await;
    let account_id = state.sessions.read().await[&a].account_id.clone();
    state
        .sessions
        .write()
        .await
        .get_mut(&second.session_id)
        .unwrap()
        .account_id = account_id;
    let guild = state
        .storage
        .create_guild(&second.user_id, "Device-owned guild")
        .await
        .unwrap();
    apply(
        &state,
        &a,
        &proof(&[9; 32], now() - 1, "New Name", "/v1/avatars/new"),
    )
    .await
    .unwrap();
    apply(
        &state,
        &second.session_id,
        &proof(&[10; 32], now() - 10, "Old Name", "/v1/avatars/old"),
    )
    .await
    .unwrap();
    let second = state.sessions.read().await[&second.session_id].clone();
    assert_eq!(second.nickname, "New Name");
    assert_eq!(second.avatar_url, "/v1/avatars/new");
    assert_eq!(second.user_id, hex::encode([10; 32]));
    assert_eq!(
        state
            .storage
            .get_guild(&guild)
            .await
            .unwrap()
            .unwrap()
            .owner_id,
        hex::encode([10; 32])
    );
}
use super::{
    BroadcastMsg, PacketId, ProfileUpdate, ProfileUpdated, State, account, apply, io, may_deliver,
    proto, session, to_payload,
};
