//! End-to-end LNEx v5 chat and channel message group tests.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration tests use explicit assertions"
)]

mod support;

#[path = "../v5_chat_cases/errors.rs"]
mod errors;
#[path = "../v5_chat_cases/events.rs"]
mod events;
#[path = "../v5_chat_cases/requests.rs"]
mod requests;

use support::*;
use vnox_gateway::{
    domain::channels,
    proto::v5::{self, client_frame::Body, server_frame::Body as Out},
};

#[tokio::test]
async fn start_typing_pair_echoes_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            112,
            Body::StartTyping(v5::StartTyping {
                channel_id: "general".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 112);
    assert!(matches!(frame.body, Some(Out::StartTypingResult(_))));
    alice.stop().await;
}

#[tokio::test]
async fn update_read_receipt_pair_echoes_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    seed_message(&f, "m-read", "device-b", "general", "text").await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            113,
            Body::UpdateReadReceipt(v5::UpdateReadReceipt {
                channel_id: "general".into(),
                last_read_message_id: "m-read".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 113);
    assert!(matches!(frame.body, Some(Out::UpdateReadReceiptResult(_))));
    alice.stop().await;
}

#[tokio::test]
async fn typing_and_read_receipt_events_are_pushed_with_zero_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    enter_text(&f, &f.bob, "general").await;
    seed_message(&f, "m-receipt", "device-b", "general", "text").await;
    let mut bob = connect(&f, &f.bob);
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            212,
            Body::StartTyping(v5::StartTyping {
                channel_id: "general".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 212);
    let event = bob.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::TypingEvent(typing)) = event.body else {
        panic!("expected TypingEvent");
    };
    assert_eq!(typing.user_id, "device-a");
    assert_eq!(typing.nickname, "Alice");
    assert_eq!(typing.channel_id, "general");

    let frame = alice
        .send(
            213,
            Body::UpdateReadReceipt(v5::UpdateReadReceipt {
                channel_id: "general".into(),
                last_read_message_id: "m-receipt".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 213);
    let event = bob.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::ReadReceiptEvent(receipt)) = event.body else {
        panic!("expected ReadReceiptEvent");
    };
    assert_eq!(receipt.channel_id, "general");
    assert_eq!(receipt.user_id, "device-a");
    assert_eq!(receipt.last_read_message_id, "m-receipt");
    bob.stop().await;
    alice.stop().await;
}

#[tokio::test]
async fn voice_state_event_is_pushed_with_zero_request_id() {
    let f = fixture(Vec::new(), false).await;
    channels::join(&f.state.channels, "voice", &f.alice).await;
    f.state
        .sessions
        .write()
        .await
        .get_mut(&f.alice)
        .unwrap()
        .voice_channel_id = Some("voice".into());
    let mut alice = connect(&f, &f.alice);
    alice.ping(214).await;
    vnox_gateway::handler::channel::revoke_channel(&f.state, "voice").await;
    let event = alice.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::VoiceStateEvent(state)) = event.body else {
        panic!("expected VoiceStateEvent");
    };
    assert_eq!(state.user_id, "device-a");
    assert_eq!(state.channel_id, "voice");
    assert_eq!(state.state, v5::VoiceConnectionState::Disconnected as i32);
    alice.stop().await;
}

#[tokio::test]
async fn message_events_are_pushed_with_zero_request_id() {
    let f = fixture(Vec::new(), false).await;
    enter_text(&f, &f.alice, "general").await;
    enter_text(&f, &f.bob, "general").await;
    seed_message(&f, "m-edit-event", "device-a", "general", "before").await;
    let mut bob = connect(&f, &f.bob);
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            210,
            Body::EditMessage(v5::EditMessage {
                message_id: "m-edit-event".into(),
                channel_id: "general".into(),
                content: "after".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 210);
    let event = bob.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::MessageEditedEvent(edited)) = event.body else {
        panic!("expected MessageEditedEvent");
    };
    let message = edited.message.unwrap();
    assert_eq!(message.message_id, "m-edit-event");
    assert_eq!(message.content, "after");
    assert!(message.edited);
    let own = alice.read().await;
    assert_eq!(own.request_id, 0);
    assert!(matches!(own.body, Some(Out::MessageEditedEvent(_))));

    let frame = alice
        .send(
            211,
            Body::DeleteMessage(v5::DeleteMessage {
                message_id: "m-edit-event".into(),
                channel_id: "general".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 211);
    let event = bob.read().await;
    assert_eq!(event.request_id, 0);
    let Some(Out::MessageDeletedEvent(deleted)) = event.body else {
        panic!("expected MessageDeletedEvent");
    };
    assert_eq!(deleted.message_id, "m-edit-event");
    assert_eq!(deleted.channel_id, "general");
    bob.stop().await;
    alice.stop().await;
}
