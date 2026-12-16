use super::*;
use vnox_gateway::domain::session;

#[tokio::test]
async fn legacy_without_feature_retains_chat_join_ping_and_voice_session() {
    let (storage, path) = db::database().await;
    let mut s = state(storage).await;
    let (tx, mut voice_bridge) = tokio::sync::broadcast::channel(16);
    s.voice_member_tx = Some(tx);
    let actor = db::actor(&db::account(), 150);
    let sid = admit(&s, &actor).await;
    let mut w = Wire::new();
    assert!(
        session::get(&s.sessions, &sid)
            .await
            .unwrap()
            .capabilities
            .is_empty()
    );
    d_err(w.device(&s, &sid, &registration(), true).await, 2);
    q_err(w.queue(&s, &sid, &pull(), true).await, 2);
    b_err(w.blob(&s, &sid, &get("private"), true).await, 2);
    w.ping(&s, &sid).await;
    w.dispatch_only(
        &s,
        &sid,
        PacketId::JoinChannel,
        &JoinChannelPayload {
            channel_id: "general".into(),
        }
        .encode_to_vec(),
    )
    .await;
    let frame = w.receive_server_frame().await;
    assert_eq!(frame.request_id, 1);
    let Some(v5::server_frame::Body::Legacy(legacy)) = frame.body else {
        panic!("expected ChannelState");
    };
    assert_eq!(legacy.packet_id, PacketId::ChannelState as u32);
    assert_eq!(
        ChannelStatePayload::decode(legacy.payload.as_slice())
            .unwrap()
            .channel_id,
        "general"
    );
    let mut broadcasts = s.broadcast.subscribe();
    let chat = ChatMessagePayload {
        message_id: db::account(),
        channel_id: "general".into(),
        content: "legacy chat".into(),
        sender_id: "spoof".into(),
        ..Default::default()
    };
    w.dispatch_only(&s, &sid, PacketId::ChatMessage, &chat.encode_to_vec())
        .await;
    let event = broadcasts.recv().await.unwrap();
    let encoded = vnox_gateway::net::outbound::encode(&event.data, 0);
    let body = &encoded[4..];
    let frame = v5::ServerFrame::decode(body).unwrap();
    let Some(v5::server_frame::Body::Legacy(legacy)) = frame.body else {
        panic!("expected Legacy broadcast");
    };
    assert_eq!(legacy.packet_id, PacketId::ChatMessage as u32);
    let message = ChatMessagePayload::decode(legacy.payload.as_slice()).unwrap();
    assert_eq!(message.sender_id, actor.device_id);
    assert_eq!(message.content, "legacy chat");
    assert_eq!(s.storage.get_history("general", 50).await.unwrap().len(), 1);
    w.dispatch_only(
        &s,
        &sid,
        PacketId::JoinChannel,
        &JoinChannelPayload {
            channel_id: "voice".into(),
        }
        .encode_to_vec(),
    )
    .await;
    let frame = w.receive_server_frame().await;
    let Some(v5::server_frame::Body::Legacy(legacy)) = frame.body else {
        panic!("expected ChannelState");
    };
    assert_eq!(legacy.packet_id, PacketId::ChannelState as u32);
    assert_eq!(
        ChannelStatePayload::decode(legacy.payload.as_slice())
            .unwrap()
            .kind,
        "voice"
    );
    let frame = w.receive_server_frame().await;
    assert_eq!(frame.request_id, 0);
    let Some(v5::server_frame::Body::VoiceSessionEvent(credentials)) = frame.body else {
        panic!("expected VoiceSessionEvent");
    };
    assert_eq!(credentials.channel_id, "voice");
    assert_eq!(credentials.route_id.len(), 16);
    assert_eq!(credentials.c2s_key.len(), 32);
    assert_eq!(credentials.s2c_key.len(), 32);
    let bridge: serde_json::Value =
        serde_json::from_str(&voice_bridge.recv().await.unwrap()).unwrap();
    assert_eq!(bridge["session_id"], sid);
    assert_eq!(bridge["channel_id"], "voice");
    let current = session::get(&s.sessions, &sid).await.unwrap();
    assert_eq!(current.channel_id.as_deref(), Some("general"));
    assert_eq!(current.voice_channel_id.as_deref(), Some("voice"));
    // Legacy chat remains usable while voice membership is active.
    let chat = ChatMessagePayload {
        message_id: db::account(),
        content: "during voice".into(),
        ..chat
    };
    w.dispatch_only(&s, &sid, PacketId::ChatMessage, &chat.encode_to_vec())
        .await;
    assert_eq!(s.storage.get_history("general", 50).await.unwrap().len(), 2);
    d_err(w.device(&s, &sid, &registration(), true).await, 2);
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_devices").await,
        0
    );
    w.ping(&s, &sid).await;
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}
