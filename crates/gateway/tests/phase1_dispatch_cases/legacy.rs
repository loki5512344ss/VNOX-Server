use super::*;
use vnox_gateway::domain::session;
use vnox_gateway::proto::v5::{self, client_frame::Body, server_frame::Body as Out};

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
        !session::get(&s.sessions, &sid)
            .await
            .unwrap()
            .client_features
            .lnex_phase1
    );
    d_err(w.device(&s, &sid, &registration(), true).await, 2);
    q_err(w.queue(&s, &sid, &pull(), true).await, 2);
    b_err(w.blob(&s, &sid, &get("private"), true).await, 2);
    w.ping(&s, &sid).await;
    // Old feature report has tags 1..3 and no tag 4, not a Phase 1 opt-in.
    w.dispatch_only(&s, &sid, PacketId::ClientFeatures, &[8, 1, 16, 1, 24, 1])
        .await;
    let features = session::get(&s.sessions, &sid)
        .await
        .unwrap()
        .client_features;
    assert!(features.node_settings && features.channel_structure && features.forums);
    assert!(!features.lnex_phase1);
    let frame = w
        .call_v5(
            &s,
            &sid,
            client_frame(
                43,
                Body::JoinChannel(v5::JoinChannel {
                    channel_id: "general".into(),
                }),
            ),
        )
        .await;
    let Some(Out::JoinChannelResult(result)) = frame.body else {
        panic!("expected JoinChannelResult");
    };
    let snapshot = result.channel.unwrap();
    assert_eq!(snapshot.channel_id, "general");
    assert_eq!(snapshot.kind, v5::ChannelKind::Text as i32);
    let mut broadcasts = s.broadcast.subscribe();
    let frame = w
        .call_v5(
            &s,
            &sid,
            client_frame(
                44,
                Body::SendChatMessage(v5::SendChatMessage {
                    message_id: db::account(),
                    channel_id: "general".into(),
                    content: "legacy chat".into(),
                    ..Default::default()
                }),
            ),
        )
        .await;
    let Some(Out::SendChatMessageResult(result)) = frame.body else {
        panic!("expected SendChatMessageResult");
    };
    let sent = result.message.unwrap();
    assert_eq!(sent.sender_id, actor.device_id);
    assert_eq!(sent.content, "legacy chat");
    let event = broadcasts.recv().await.unwrap();
    let encoded = vnox_gateway::net::outbound::encode(&event.data, 0);
    let frame = v5::ServerFrame::decode(&encoded[4..]).unwrap();
    assert_eq!(frame.request_id, 0);
    let Some(Out::ChatMessageEvent(event)) = frame.body else {
        panic!("expected ChatMessageEvent broadcast");
    };
    let message = event.message.unwrap();
    assert_eq!(message.sender_id, actor.device_id);
    assert_eq!(message.content, "legacy chat");
    assert_eq!(s.storage.get_history("general", 50).await.unwrap().len(), 1);
    let frame = w
        .call_v5(
            &s,
            &sid,
            client_frame(
                45,
                Body::JoinChannel(v5::JoinChannel {
                    channel_id: "voice".into(),
                }),
            ),
        )
        .await;
    let Some(Out::JoinChannelResult(result)) = frame.body else {
        panic!("expected JoinChannelResult");
    };
    let snapshot = result.channel.unwrap();
    assert_eq!(snapshot.kind, v5::ChannelKind::Voice as i32);
    let frame = w.receive_frame().await;
    let Some(Out::Legacy(legacy)) = frame.body else {
        panic!("expected legacy VoiceSession frame");
    };
    assert_eq!(legacy.packet_id, PacketId::VoiceSession as u32);
    let credentials = VoiceSession::decode(legacy.payload.as_slice()).unwrap();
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
    // Chat remains usable while voice membership is active.
    let frame = w
        .call_v5(
            &s,
            &sid,
            client_frame(
                46,
                Body::SendChatMessage(v5::SendChatMessage {
                    message_id: db::account(),
                    channel_id: "general".into(),
                    content: "during voice".into(),
                    ..Default::default()
                }),
            ),
        )
        .await;
    assert!(matches!(frame.body, Some(Out::SendChatMessageResult(_))));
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
