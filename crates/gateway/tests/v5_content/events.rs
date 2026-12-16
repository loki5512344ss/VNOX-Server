use crate::support::{
    DEVICE, add_session, fixture, make_channel, ping, profile_proof, read, send, stop, user_id,
    write,
};
use prost::Message;
use vnox_gateway::{
    domain::channels::{self, ChannelKind},
    net::outbound::{MessageSink, ServerMessage, SessionSink},
    proto::{
        JoinChannelPayload, PacketId,
        v5::{
            self, Capability, ForumOperation, MediaAction, client_frame::Body,
            server_frame::Body as Out,
        },
    },
};

#[tokio::test]
async fn user_role_updated_event_push_uses_zero_request_id() {
    let f = fixture(vec![]).await;
    let guild = f
        .state
        .storage
        .create_guild(&user_id(), "Push")
        .await
        .unwrap();
    let (task, mut peer) = f.connect();
    write(&mut peer, 401, Body::ListGuilds(v5::ListGuilds {})).await;
    let push = read(&mut peer).await;
    assert_eq!(push.request_id, 0);
    let Some(Out::UserRoleUpdatedEvent(event)) = push.body else {
        panic!("expected UserRoleUpdatedEvent");
    };
    assert_eq!(event.guild_id, guild);
    assert_eq!(event.user_id, user_id());
    let result = read(&mut peer).await;
    assert_eq!(result.request_id, 401);
    assert!(matches!(result.body, Some(Out::ListGuildsResult(_))));
    ping(&mut peer, 402).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn voice_session_event_push_uses_zero_request_id() {
    let mut f = fixture(vec![]).await;
    make_channel(&f, "voice-room", ChannelKind::Voice, None).await;
    let (voice_tx, mut voice_rx) = tokio::sync::broadcast::channel(8);
    f.state.voice_member_tx = Some(voice_tx);
    let (task, mut peer) = f.connect();
    let join = JoinChannelPayload {
        channel_id: "voice-room".into(),
    };
    write(
        &mut peer,
        403,
        Body::Legacy(v5::LegacyPacket {
            packet_id: PacketId::JoinChannel as u32,
            payload: join.encode_to_vec(),
        }),
    )
    .await;
    let state = read(&mut peer).await;
    assert_eq!(state.request_id, 403);
    let Some(Out::Legacy(legacy)) = state.body else {
        panic!("expected ChannelState");
    };
    assert_eq!(legacy.packet_id, PacketId::ChannelState as u32);
    let push = read(&mut peer).await;
    assert_eq!(push.request_id, 0);
    let Some(Out::VoiceSessionEvent(event)) = push.body else {
        panic!("expected VoiceSessionEvent");
    };
    assert_eq!(event.channel_id, "voice-room");
    assert_eq!(event.route_id.len(), 16);
    assert_eq!(event.c2s_key.len(), 32);
    assert_eq!(event.s2c_key.len(), 32);
    assert!(voice_rx.try_recv().is_ok());
    ping(&mut peer, 404).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn media_event_push_uses_zero_request_id() {
    let f = fixture(vec![]).await;
    make_channel(&f, "voice-room", ChannelKind::Voice, None).await;
    channels::join(&f.state.channels, "voice-room", &f.sid).await;
    let share_id = uuid::Uuid::new_v4().to_string();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        405,
        Body::ControlMedia(v5::ControlMedia {
            action: MediaAction::Start as i32,
            channel_id: "voice-room".into(),
            share_id: share_id.clone(),
            ..Default::default()
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::ControlMediaResult(_))));
    let push = read(&mut peer).await;
    assert_eq!(push.request_id, 0);
    let Some(Out::MediaEvent(event)) = push.body else {
        panic!("expected MediaEvent");
    };
    assert_eq!(event.action, MediaAction::Start as i32);
    assert_eq!(event.channel_id, "voice-room");
    assert_eq!(event.share_id, share_id);
    assert_eq!(event.sender_session_id, f.sid);
    assert_eq!(event.publisher_user_id, user_id());
    ping(&mut peer, 406).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn profile_updated_event_push_uses_zero_request_id() {
    let f = fixture(vec![Capability::LiveProfiles]).await;
    channels::join(&f.state.channels, "general", &f.sid).await;
    f.state
        .sessions
        .write()
        .await
        .get_mut(&f.sid)
        .unwrap()
        .channel_id = Some("general".into());
    let proof = profile_proof(&DEVICE, "New Name", "/v1/avatars/new");
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        407,
        Body::UpdateProfile(v5::UpdateProfile {
            account_proof: proof,
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::UpdateProfileResult(_))));
    let push = read(&mut peer).await;
    assert_eq!(push.request_id, 0);
    let Some(Out::ProfileUpdatedEvent(event)) = push.body else {
        panic!("expected ProfileUpdatedEvent");
    };
    assert_eq!(event.user_id, user_id());
    assert_eq!(event.nickname, "New Name");
    assert_eq!(event.avatar_url, "/v1/avatars/new");
    ping(&mut peer, 408).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn node_settings_updated_event_push_uses_zero_request_id() {
    let f = fixture(vec![Capability::NodeSettings]).await;
    let peer_sid = add_session(&f.state, [8; 32], "Peer", vec![Capability::NodeSettings]).await;
    let (task_a, mut peer_a) = f.connect();
    let (task_b, mut peer_b) = f.connect_sid(&peer_sid);
    let frame = send(
        &mut peer_a,
        409,
        Body::UpdateNodeSettings(v5::UpdateNodeSettings {
            update: true,
            display_name: "Changed Node".into(),
            description: "Changed Description".into(),
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::UpdateNodeSettingsResult(_))));
    let push = read(&mut peer_b).await;
    assert_eq!(push.request_id, 0);
    let Some(Out::NodeSettingsUpdatedEvent(event)) = push.body else {
        panic!("expected NodeSettingsUpdatedEvent");
    };
    assert_eq!(event.display_name, "Changed Node");
    assert_eq!(event.description, "Changed Description");
    ping(&mut peer_a, 410).await;
    stop(task_a, peer_a).await;
    stop(task_b, peer_b).await;
    f.cleanup().await;
}

#[tokio::test]
async fn forum_changed_event_push_uses_zero_request_id() {
    let f = fixture(vec![Capability::Forums]).await;
    make_channel(&f, "forum", ChannelKind::Forum, None).await;
    channels::join(&f.state.channels, "forum", &f.sid).await;
    let peer_sid = add_session(&f.state, [8; 32], "Peer", vec![Capability::Forums]).await;
    channels::join(&f.state.channels, "forum", &peer_sid).await;
    for sid in [&f.sid, &peer_sid] {
        f.state
            .sessions
            .write()
            .await
            .get_mut(sid)
            .unwrap()
            .channel_id = Some("forum".into());
    }
    let (task_a, mut peer_a) = f.connect();
    let (task_b, mut peer_b) = f.connect_sid(&peer_sid);
    let frame = send(
        &mut peer_a,
        411,
        Body::ManageForum(v5::ManageForum {
            operation: ForumOperation::Create as i32,
            channel_id: "forum".into(),
            topic_id: uuid::Uuid::new_v4().to_string(),
            title: "Topic".into(),
            content: "Hello forum".into(),
            message_id: uuid::Uuid::new_v4().to_string(),
            ..Default::default()
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::ManageForumResult(_))));
    let push = read(&mut peer_b).await;
    assert_eq!(push.request_id, 0);
    let Some(Out::ForumChangedEvent(event)) = push.body else {
        panic!("expected ForumChangedEvent");
    };
    assert_eq!(event.channel_id, "forum");
    assert_eq!(event.topic.unwrap().title, "Topic");
    assert_eq!(event.post.unwrap().message.unwrap().content, "Hello forum");
    ping(&mut peer_a, 412).await;
    stop(task_a, peer_a).await;
    stop(task_b, peer_b).await;
    f.cleanup().await;
}

#[tokio::test]
async fn server_disconnect_push_uses_zero_request_id() {
    let (mut server, mut peer) = tokio::io::duplex(4096);
    let mut seq = 0;
    let mut sink = SessionSink::new(&mut server, &mut seq);
    sink.set_request_id(999);
    sink.send(ServerMessage::Disconnect(v5::Disconnect {
        reason: "closing".into(),
    }))
    .await
    .unwrap();
    let frame = read(&mut peer).await;
    assert_eq!(frame.request_id, 0);
    let Some(Out::Disconnect(disconnect)) = frame.body else {
        panic!("expected Disconnect");
    };
    assert_eq!(disconnect.reason, "closing");
}

#[tokio::test]
async fn client_disconnect_closes_without_response() {
    let f = fixture(vec![]).await;
    let (task, mut peer) = f.connect();
    write(
        &mut peer,
        413,
        Body::Disconnect(v5::Disconnect {
            reason: "bye".into(),
        }),
    )
    .await;
    assert!(task.await.unwrap().is_ok());
    f.cleanup().await;
}
