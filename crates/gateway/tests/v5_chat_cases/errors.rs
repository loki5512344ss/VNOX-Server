use crate::support::*;
use vnox_gateway::proto::v5::{self, client_frame::Body};

#[tokio::test]
async fn error_is_top_level_with_echo_and_connection_stays_alive() {
    let f = fixture(Vec::new(), false).await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            301,
            Body::JoinChannel(v5::JoinChannel {
                channel_id: "missing".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 301);
    assert_eq!(error_code(&frame), v5::ErrorCode::NotFound);
    alice.ping(302).await;
    alice.stop().await;
}

#[tokio::test]
async fn invalid_channel_kind_is_rejected_with_echo() {
    let f = fixture(Vec::new(), true).await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            303,
            Body::CreateChannel(v5::CreateChannel {
                channel_id: "bad-kind".into(),
                channel_name: "Bad".into(),
                kind: 99,
                ..Default::default()
            }),
        )
        .await;
    assert_eq!(frame.request_id, 303);
    assert_eq!(error_code(&frame), v5::ErrorCode::InvalidRequest);
    alice.ping(304).await;
    alice.stop().await;
}

#[tokio::test]
async fn channel_kind_without_capability_returns_capability_required() {
    let f = fixture(Vec::new(), false).await;
    let mut alice = connect(&f, &f.alice);
    for (request_id, kind) in [
        (305, v5::ChannelKind::Category),
        (306, v5::ChannelKind::Forum),
    ] {
        let frame = alice
            .send(
                request_id,
                Body::CreateChannel(v5::CreateChannel {
                    channel_id: format!("cap-{request_id}"),
                    channel_name: "Capability".into(),
                    kind: kind as i32,
                    ..Default::default()
                }),
            )
            .await;
        assert_eq!(frame.request_id, request_id);
        assert_eq!(error_code(&frame), v5::ErrorCode::CapabilityRequired);
    }
    alice.ping(307).await;
    alice.stop().await;
}

#[tokio::test]
async fn duplicate_channel_and_default_delete_errors_echo_request_id() {
    let f = fixture(Vec::new(), true).await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice
        .send(
            308,
            Body::CreateChannel(v5::CreateChannel {
                channel_id: "duplicate".into(),
                channel_name: "Duplicate".into(),
                kind: v5::ChannelKind::Text as i32,
                ..Default::default()
            }),
        )
        .await;
    assert_eq!(frame.request_id, 308);
    assert!(matches!(
        frame.body,
        Some(v5::server_frame::Body::CreateChannelResult(_))
    ));
    let frame = alice
        .send(
            309,
            Body::CreateChannel(v5::CreateChannel {
                channel_id: "duplicate".into(),
                channel_name: "Duplicate".into(),
                kind: v5::ChannelKind::Text as i32,
                ..Default::default()
            }),
        )
        .await;
    assert_eq!(frame.request_id, 309);
    assert_eq!(error_code(&frame), v5::ErrorCode::Conflict);
    let frame = alice
        .send(
            310,
            Body::DeleteChannel(v5::DeleteChannel {
                channel_id: "general".into(),
            }),
        )
        .await;
    assert_eq!(frame.request_id, 310);
    assert_eq!(error_code(&frame), v5::ErrorCode::Forbidden);
    alice.ping(311).await;
    alice.stop().await;
}

#[tokio::test]
async fn empty_body_answers_not_supported_and_connection_stays_alive() {
    let f = fixture(Vec::new(), false).await;
    let mut alice = connect(&f, &f.alice);
    let frame = alice.send_empty_body(400).await;
    assert_eq!(frame.request_id, 400);
    assert_eq!(error_code(&frame), v5::ErrorCode::NotSupported);
    alice.ping(500).await;
    alice.stop().await;
}
