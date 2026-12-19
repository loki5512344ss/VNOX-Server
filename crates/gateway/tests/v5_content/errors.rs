use crate::support::{error_of, fixture, ping, send, stop};
use vnox_gateway::{
    net::io,
    proto::v5::{
        self, Capability, ClientFrame, ErrorCode, ForumOperation, client_frame::Body,
    },
};

#[tokio::test]
async fn request_error_is_top_level_with_echo_and_connection_alive() {
    let f = fixture(vec![]).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        501,
        Body::CreateGuild(v5::CreateGuild { name: "x".into() }),
    )
    .await;
    let error = error_of(frame);
    assert_eq!(error.code, ErrorCode::InvalidRequest as i32);
    assert!(!error.message.is_empty());
    ping(&mut peer, 502).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn profile_and_forum_failures_are_top_level_with_request_id() {
    let f = fixture(vec![Capability::LiveProfiles, Capability::Forums]).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        503,
        Body::UpdateProfile(v5::UpdateProfile {
            account_proof: vec![1, 2, 3],
        }),
    )
    .await;
    assert_eq!(error_of(frame).code, ErrorCode::AuthFailed as i32);
    let frame = send(
        &mut peer,
        504,
        Body::ManageForum(v5::ManageForum {
            operation: 99,
            channel_id: "forum".into(),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(error_of(frame).code, ErrorCode::InvalidRequest as i32);
    ping(&mut peer, 505).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn content_requests_without_capability_get_capability_required() {
    let f = fixture(vec![]).await;
    let (task, mut peer) = f.connect();
    for (request_id, body) in [
        (
            510,
            Body::UpdateProfile(v5::UpdateProfile {
                account_proof: vec![],
            }),
        ),
        (
            511,
            Body::UpdateNodeSettings(v5::UpdateNodeSettings {
                update: false,
                ..Default::default()
            }),
        ),
        (
            512,
            Body::ManageForum(v5::ManageForum {
                operation: ForumOperation::List as i32,
                channel_id: "forum".into(),
                ..Default::default()
            }),
        ),
    ] {
        let frame = send(&mut peer, request_id, body).await;
        assert_eq!(error_of(frame).code, ErrorCode::CapabilityRequired as i32);
    }
    ping(&mut peer, 513).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn empty_body_answers_not_supported_and_connection_stays_alive() {
    let f = fixture(vec![]).await;
    let (task, mut peer) = f.connect();
    io::send_client_frame(
        &mut peer,
        &ClientFrame {
            request_id: 600,
            body: None,
        },
    )
    .await
    .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 600);
    assert_eq!(error_of(frame).code, ErrorCode::NotSupported as i32);
    ping(&mut peer, 700).await;
    stop(task, peer).await;
    f.cleanup().await;
}
