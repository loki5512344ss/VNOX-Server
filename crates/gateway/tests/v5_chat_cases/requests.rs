use crate::support::*;
use vnox_gateway::{
    domain::channels,
    proto::v5::{self, client_frame::Body, server_frame::Body as Out},
};

#[tokio::test]
async fn send_chat_message_pair_echoes_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            101,
            Body::SendChatMessage(v5::SendChatMessage {
                message_id: "m-1".into(),
                channel_id: "general".into(),
                content: "hello".into(),
                timestamp: 123,
                reply_to: Some("m-0".into()),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 101);
    let Some(Out::SendChatMessageResult(result)) = frame.body else {
        panic!("expected SendChatMessageResult");
    };
    let message = result.message.unwrap();
    assert_eq!(message.message_id, "m-1");
    assert_eq!(message.channel_id, "general");
    assert_eq!(message.sender_id, "device-a");
    assert_eq!(message.content, "hello");
    assert_eq!(message.timestamp, 123);
    assert!(!message.edited);
    assert_eq!(message.reply_to.as_deref(), Some("m-0"));
    alice.stop().await;
}

#[tokio::test]
async fn join_channel_pair_echoes_request_id() {
    let f = fixture(Vec::new(), false).await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            102,
            Body::JoinChannel(v5::JoinChannel {
                channel_id: "general".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 102);
    let Some(Out::JoinChannelResult(result)) = frame.body else {
        panic!("expected JoinChannelResult");
    };
    let channel = result.channel.unwrap();
    assert_eq!(channel.channel_id, "general");
    assert_eq!(channel.kind, v5::ChannelKind::Text as i32);
    assert_eq!(channel.members.len(), 1);
    assert_eq!(channel.members[0].user_id, "device-a");
    alice.stop().await;
}

#[tokio::test]
async fn leave_channel_pair_echoes_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            103,
            Body::LeaveChannel(v5::LeaveChannel {
                channel_id: "general".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 103);
    assert!(matches!(frame.body, Some(Out::LeaveChannelResult(_))));
    assert_eq!(
        f.state.sessions.read().await[&f.alice]
            .channel_id
            .as_deref(),
        None
    );
    alice.stop().await;
}

#[tokio::test]
async fn create_channel_pair_echoes_request_id() {
    let f = fixture(Vec::new(), true).await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            104,
            Body::CreateChannel(v5::CreateChannel {
                channel_id: "new-channel".into(),
                channel_name: "New channel".into(),
                kind: v5::ChannelKind::Text as i32,
                position: 4,
                ..Default::default()
            }),
        )
        .await;
    assert_eq!(frame.request_id, 104);
    let Some(Out::CreateChannelResult(result)) = frame.body else {
        panic!("expected CreateChannelResult");
    };
    let channel = result.channel.unwrap();
    assert_eq!(channel.channel_id, "new-channel");
    assert_eq!(channel.kind, v5::ChannelKind::Text as i32);
    assert_eq!(channel.position, 4);
    assert!(
        channels::get_channel(&f.state.channels, "new-channel")
            .await
            .is_some()
    );
    alice.stop().await;
}

#[tokio::test]
async fn delete_channel_pair_echoes_request_id() {
    let f = fixture(Vec::new(), true).await;
    seed_channel(&f, "gone", "Gone", channels::ChannelKind::Text).await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            105,
            Body::DeleteChannel(v5::DeleteChannel {
                channel_id: "gone".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 105);
    assert!(matches!(frame.body, Some(Out::DeleteChannelResult(_))));
    assert!(
        channels::get_channel(&f.state.channels, "gone")
            .await
            .is_none()
    );
    alice.stop().await;
}

#[tokio::test]
async fn edit_channel_pair_echoes_request_id() {
    let f = fixture(Vec::new(), true).await;
    seed_channel(&f, "renamed", "Before", channels::ChannelKind::Text).await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            106,
            Body::EditChannel(v5::EditChannel {
                channel_id: "renamed".into(),
                channel_name: "After".into(),
                position: Some(7),
                ..Default::default()
            }),
        )
        .await;
    assert_eq!(frame.request_id, 106);
    assert!(matches!(frame.body, Some(Out::EditChannelResult(_))));
    let channel = channels::get_channel(&f.state.channels, "renamed")
        .await
        .unwrap();
    assert_eq!(channel.name, "After");
    assert_eq!(channel.position, 7);
    alice.stop().await;
}

#[tokio::test]
async fn list_channels_pair_echoes_request_id() {
    let f = fixture(Vec::new(), false).await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(107, Body::ListChannels(v5::ListChannels { guild_id: None }))
        .await;
    assert_eq!(frame.request_id, 107);
    let Some(Out::ListChannelsResult(result)) = frame.body else {
        panic!("expected ListChannelsResult");
    };
    let general = result
        .channels
        .iter()
        .find(|channel| channel.channel_id == "general")
        .unwrap();
    assert_eq!(general.kind, v5::ChannelKind::Text as i32);
    assert!(result.channels.iter().any(|c| c.channel_id == "voice"));
    alice.stop().await;
}

#[tokio::test]
async fn add_reaction_pair_echoes_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    seed_message(&f, "m-add", "device-b", "general", "text").await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            108,
            Body::AddReaction(v5::AddReaction {
                message_id: "m-add".into(),
                channel_id: "general".into(),
                emoji: "+1".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 108);
    assert!(matches!(frame.body, Some(Out::AddReactionResult(_))));
    alice.stop().await;
}

#[tokio::test]
async fn remove_reaction_pair_echoes_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    seed_message(&f, "m-remove", "device-b", "general", "text").await;
    f.state
        .storage
        .add_reaction("m-remove", "device-a", "+1")
        .await
        .unwrap();
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            109,
            Body::RemoveReaction(v5::RemoveReaction {
                message_id: "m-remove".into(),
                channel_id: "general".into(),
                emoji: "+1".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 109);
    assert!(matches!(frame.body, Some(Out::RemoveReactionResult(_))));
    assert!(
        !f.state
            .storage
            .has_user_reacted("m-remove", "device-a", "+1")
            .await
            .unwrap()
    );
    alice.stop().await;
}

#[tokio::test]
async fn edit_message_pair_echoes_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    seed_message(&f, "m-edit", "device-a", "general", "before").await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            110,
            Body::EditMessage(v5::EditMessage {
                message_id: "m-edit".into(),
                channel_id: "general".into(),
                content: "after".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 110);
    assert!(matches!(frame.body, Some(Out::EditMessageResult(_))));
    assert_eq!(
        f.state
            .storage
            .get_message("m-edit")
            .await
            .unwrap()
            .unwrap()
            .content,
        "after"
    );
    alice.stop().await;
}

#[tokio::test]
async fn delete_message_pair_echoes_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    seed_message(&f, "m-delete", "device-a", "general", "text").await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            111,
            Body::DeleteMessage(v5::DeleteMessage {
                message_id: "m-delete".into(),
                channel_id: "general".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 111);
    assert!(matches!(frame.body, Some(Out::DeleteMessageResult(_))));
    assert!(
        f.state
            .storage
            .get_message("m-delete")
            .await
            .unwrap()
            .is_none()
    );
    alice.stop().await;
}
