use crate::support::{
    DEVICE, fixture, make_channel, make_guild, make_hook, ping, png, profile_proof, read, send,
    stop, user_id,
};
use vnox_gateway::{
    domain::channels::{self, ChannelKind},
    proto::v5::{
        self, Capability, ForumOperation, MediaAction, WebhookDirection, WebhookProvider,
        client_frame::Body, server_frame::Body as Out,
    },
};

#[tokio::test]
async fn create_webhook_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Hooks").await;
    make_channel(&f, "hooks", ChannelKind::Text, Some(&guild)).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        350,
        Body::CreateWebhook(v5::CreateWebhook {
            channel_id: "hooks".into(),
            name: "Builds".into(),
            direction: WebhookDirection::Incoming as i32,
            provider: WebhookProvider::Generic as i32,
            endpoint: String::new(),
        }),
    )
    .await;
    let Some(Out::CreateWebhookResult(result)) = frame.body else {
        panic!("expected CreateWebhookResult");
    };
    let hook = result.hook.unwrap();
    assert_eq!(hook.channel_id, "hooks");
    assert_eq!(hook.name, "Builds");
    assert_eq!(hook.direction, WebhookDirection::Incoming as i32);
    assert_eq!(hook.provider, WebhookProvider::Generic as i32);
    assert!(!hook.revoked);
    assert!(!result.secret.is_empty());
    ping(&mut peer, 351).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn list_webhooks_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Hooks").await;
    make_channel(&f, "hooks", ChannelKind::Text, Some(&guild)).await;
    let hook = make_hook(&f, "hooks", &guild, "CI").await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        352,
        Body::ListWebhooks(v5::ListWebhooks {
            channel_id: "hooks".into(),
        }),
    )
    .await;
    let Some(Out::ListWebhooksResult(result)) = frame.body else {
        panic!("expected ListWebhooksResult");
    };
    assert_eq!(result.hooks.len(), 1);
    assert_eq!(result.hooks[0].id, hook);
    ping(&mut peer, 353).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn rotate_webhook_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Hooks").await;
    make_channel(&f, "hooks", ChannelKind::Text, Some(&guild)).await;
    let hook = make_hook(&f, "hooks", &guild, "CI").await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        354,
        Body::RotateWebhook(v5::RotateWebhook { id: hook.clone() }),
    )
    .await;
    let Some(Out::RotateWebhookResult(result)) = frame.body else {
        panic!("expected RotateWebhookResult");
    };
    assert_eq!(result.hook.unwrap().id, hook);
    assert!(!result.secret.is_empty());
    ping(&mut peer, 355).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn revoke_webhook_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Hooks").await;
    make_channel(&f, "hooks", ChannelKind::Text, Some(&guild)).await;
    let hook = make_hook(&f, "hooks", &guild, "CI").await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        356,
        Body::RevokeWebhook(v5::RevokeWebhook { id: hook.clone() }),
    )
    .await;
    let Some(Out::RevokeWebhookResult(result)) = frame.body else {
        panic!("expected RevokeWebhookResult");
    };
    let hook_info = result.hook.unwrap();
    assert_eq!(hook_info.id, hook);
    assert!(hook_info.revoked);
    assert!(f.state.storage.hooks("hooks").await.unwrap().is_empty());
    ping(&mut peer, 357).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn control_media_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    make_channel(&f, "voice-room", ChannelKind::Voice, None).await;
    channels::join(&f.state.channels, "voice-room", &f.sid).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        358,
        Body::ControlMedia(v5::ControlMedia {
            action: MediaAction::Watch as i32,
            channel_id: "voice-room".into(),
            share_id: String::new(),
            ..Default::default()
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::ControlMediaResult(_))));
    ping(&mut peer, 359).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn update_profile_pair_echoes_request_id() {
    let f = fixture(vec![Capability::LiveProfiles]).await;
    let proof = profile_proof(&DEVICE, "New Name", "/v1/avatars/new");
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        360,
        Body::UpdateProfile(v5::UpdateProfile {
            account_proof: proof,
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::UpdateProfileResult(_))));
    let sessions = f.state.sessions.read().await;
    let session = &sessions[&f.sid];
    assert_eq!(session.nickname, "New Name");
    assert_eq!(session.avatar_url, "/v1/avatars/new");
    drop(sessions);
    ping(&mut peer, 361).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn update_node_settings_pair_echoes_request_id() {
    let f = fixture(vec![Capability::NodeSettings]).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        362,
        Body::UpdateNodeSettings(v5::UpdateNodeSettings {
            update: true,
            display_name: "New Node".into(),
            description: "New Description".into(),
        }),
    )
    .await;
    let Some(Out::UpdateNodeSettingsResult(result)) = frame.body else {
        panic!("expected UpdateNodeSettingsResult");
    };
    assert_eq!(result.display_name, "New Node");
    assert_eq!(result.description, "New Description");
    assert_eq!(
        f.state.node_settings.read().await.clone(),
        ("New Node".into(), "New Description".into())
    );
    ping(&mut peer, 363).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn manage_forum_pair_echoes_request_id() {
    let f = fixture(vec![Capability::Forums]).await;
    make_channel(&f, "forum", ChannelKind::Forum, None).await;
    channels::join(&f.state.channels, "forum", &f.sid).await;
    f.state
        .sessions
        .write()
        .await
        .get_mut(&f.sid)
        .unwrap()
        .channel_id = Some("forum".into());
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        364,
        Body::ManageForum(v5::ManageForum {
            operation: ForumOperation::List as i32,
            channel_id: "forum".into(),
            offset: 0,
            limit: 10,
            ..Default::default()
        }),
    )
    .await;
    let Some(Out::ManageForumResult(result)) = frame.body else {
        panic!("expected ManageForumResult");
    };
    assert_eq!(result.operation, ForumOperation::List as i32);
    assert_eq!(result.channel_id, "forum");
    assert!(result.topics.is_empty());
    assert!(!result.has_more);
    ping(&mut peer, 365).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn upload_attachment_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    make_channel(&f, "uploads", ChannelKind::Text, None).await;
    f.state
        .sessions
        .write()
        .await
        .get_mut(&f.sid)
        .unwrap()
        .channel_id = Some("uploads".into());
    let data = png();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        366,
        Body::UploadAttachment(v5::UploadAttachment {
            channel_id: "uploads".into(),
            data,
        }),
    )
    .await;
    let Some(Out::UploadAttachmentResult(result)) = frame.body else {
        panic!("expected UploadAttachmentResult");
    };
    assert_eq!(result.channel_id, "uploads");
    assert_eq!(result.mime, "image/png");
    assert!(!result.attachment_id.is_empty());
    let push = read(&mut peer).await;
    assert_eq!(push.request_id, 0);
    let Some(Out::ChatMessageEvent(event)) = push.body else {
        panic!("expected ChatMessageEvent push");
    };
    let message = event.message.expect("chat message");
    assert_eq!(
        message.content,
        format!("vnox-attachment:{}", result.attachment_id)
    );
    assert_eq!(message.sender_id, user_id());
    ping(&mut peer, 367).await;
    stop(task, peer).await;
    f.cleanup().await;
}
