use crate::support::*;
use vnox_gateway::{
    domain::channels,
    proto::v5::{self, client_frame::Body, server_frame::Body as Out},
};

#[tokio::test]
async fn user_join_event_is_pushed_with_zero_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.bob, "general").await;
    let mut bob = connect(&f, &f.bob);
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            201,
            Body::JoinChannel(v5::JoinChannel {
                channel_id: "general".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 201);
    let event = bob.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::UserJoinEvent(join)) = event.body else {
        panic!("expected UserJoinEvent");
    };
    assert_eq!(join.channel_id, "general");
    assert_eq!(join.user_id, "device-a");
    assert_eq!(join.nickname, "Alice");
    assert_eq!(join.account_id, ALICE_ACCOUNT);
    bob.stop().await;
    alice.stop().await;
}

#[tokio::test]
async fn user_leave_event_is_pushed_with_zero_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    enter_text(&f, &f.bob, "general").await;
    let mut bob = connect(&f, &f.bob);
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            202,
            Body::LeaveChannel(v5::LeaveChannel {
                channel_id: "general".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 202);
    let event = bob.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::UserLeaveEvent(leave)) = event.body else {
        panic!("expected UserLeaveEvent");
    };
    assert_eq!(leave.channel_id, "general");
    assert_eq!(leave.user_id, "device-a");
    bob.stop().await;
    alice.stop().await;
}

#[tokio::test]
async fn chat_history_event_is_pushed_with_zero_request_id() {
    let f = fixture(Vec::new(), false).await;
    seed_message(&f, "m-history", "device-b", "general", "stored").await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            203,
            Body::JoinChannel(v5::JoinChannel {
                channel_id: "general".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 203);
    let event = alice.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::ChatHistoryEvent(history)) = event.body else {
        panic!("expected ChatHistoryEvent");
    };
    assert_eq!(history.channel_id, "general");
    assert_eq!(history.messages.len(), 1);
    assert_eq!(history.messages[0].content, "stored");
    alice.stop().await;
}

#[tokio::test]
async fn chat_message_event_is_pushed_with_zero_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    enter_text(&f, &f.bob, "general").await;
    let mut bob = connect(&f, &f.bob);
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            204,
            Body::SendChatMessage(v5::SendChatMessage {
                message_id: "m-event".into(),
                channel_id: "general".into(),
                content: "hello everyone".into(),
                ..Default::default()
            }),
        )
        .await;
    assert_eq!(frame.request_id, 204);
    let event = bob.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::ChatMessageEvent(chat)) = event.body else {
        panic!("expected ChatMessageEvent");
    };
    let message = chat.message.unwrap();
    assert_eq!(message.message_id, "m-event");
    assert_eq!(message.content, "hello everyone");
    assert_eq!(message.sender_id, "device-a");
    bob.stop().await;
    alice.stop().await;
}

#[tokio::test]
async fn channel_created_event_is_pushed_with_zero_request_id() {
    let f = fixture(Vec::new(), true).await;
    let mut bob = connect(&f, &f.bob);
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            205,
            Body::CreateChannel(v5::CreateChannel {
                channel_id: "made".into(),
                channel_name: "Made".into(),
                kind: v5::ChannelKind::Voice as i32,
                ..Default::default()
            }),
        )
        .await;
    assert_eq!(frame.request_id, 205);
    let event = bob.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::ChannelCreatedEvent(created)) = event.body else {
        panic!("expected ChannelCreatedEvent");
    };
    assert_eq!(created.channel_id, "made");
    assert_eq!(created.channel_name, "Made");
    assert_eq!(created.kind, v5::ChannelKind::Voice as i32);
    bob.stop().await;
    alice.stop().await;
}

#[tokio::test]
async fn channel_edited_event_is_pushed_with_zero_request_id() {
    let f = fixture(Vec::new(), true).await;
    seed_channel(&f, "edited", "Old", channels::ChannelKind::Text).await;
    let mut bob = connect(&f, &f.bob);
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            206,
            Body::EditChannel(v5::EditChannel {
                channel_id: "edited".into(),
                channel_name: "New".into(),
                ..Default::default()
            }),
        )
        .await;
    assert_eq!(frame.request_id, 206);
    let event = bob.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::ChannelEditedEvent(edited)) = event.body else {
        panic!("expected ChannelEditedEvent");
    };
    assert_eq!(edited.channel_id, "edited");
    assert_eq!(edited.channel_name, "New");
    bob.stop().await;
    alice.stop().await;
}

#[tokio::test]
async fn channel_deleted_event_is_pushed_with_zero_request_id() {
    let f = fixture(Vec::new(), true).await;
    seed_channel(&f, "removed", "Removed", channels::ChannelKind::Text).await;
    let mut bob = connect(&f, &f.bob);
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            207,
            Body::DeleteChannel(v5::DeleteChannel {
                channel_id: "removed".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 207);
    let event = bob.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::ChannelDeletedEvent(deleted)) = event.body else {
        panic!("expected ChannelDeletedEvent");
    };
    assert_eq!(deleted.channel_id, "removed");
    bob.stop().await;
    alice.stop().await;
}

#[tokio::test]
async fn reaction_events_are_pushed_with_zero_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    enter_text(&f, &f.bob, "general").await;
    seed_message(&f, "m-react", "device-b", "general", "text").await;
    let mut bob = connect(&f, &f.bob);
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            208,
            Body::AddReaction(v5::AddReaction {
                message_id: "m-react".into(),
                channel_id: "general".into(),
                emoji: "ok".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 208);
    let event = bob.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::ReactionAddedEvent(added)) = event.body else {
        panic!("expected ReactionAddedEvent");
    };
    assert_eq!(added.message_id, "m-react");
    assert_eq!(added.emoji, "ok");
    assert_eq!(added.user_id, "device-a");
    let own = alice.read().await;
    assert_eq!(own.request_id, 0);
    assert!(matches!(own.body, Some(Out::ReactionAddedEvent(_))));

    let frame = alice
        .send(
            209,
            Body::RemoveReaction(v5::RemoveReaction {
                message_id: "m-react".into(),
                channel_id: "general".into(),
                emoji: "ok".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 209);
    let event = bob.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::ReactionRemovedEvent(removed)) = event.body else {
        panic!("expected ReactionRemovedEvent");
    };
    assert_eq!(removed.message_id, "m-react");
    assert_eq!(removed.user_id, "device-a");
    bob.stop().await;
    alice.stop().await;
}
