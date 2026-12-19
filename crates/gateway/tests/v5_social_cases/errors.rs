use crate::support::{error_code, fixture, ping, send, stop, user};
use vnox_gateway::{
    net::io,
    proto::v5::{self, ClientFrame, ErrorCode, client_frame::Body},
};

#[tokio::test]
async fn dm_to_self_is_top_level_invalid_request_with_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let sid = f.add_session(&alice, "alice").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        901,
        Body::StartDm(v5::StartDm {
            target_user_id: alice,
        }),
    )
    .await;
    assert_eq!(error_code(frame), ErrorCode::InvalidRequest);
    ping(&mut peer, 902).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn blocked_friend_request_is_top_level_forbidden_with_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    f.state.storage.block_user(&bob, &alice).await.unwrap();
    let sid = f.add_session(&alice, "alice").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        903,
        Body::RequestFriend(v5::RequestFriend { to_user_id: bob }),
    )
    .await;
    assert_eq!(error_code(frame), ErrorCode::Forbidden);
    assert_eq!(
        crate::db::scalar(&f.state.storage, "SELECT COUNT(*) FROM friend_requests").await,
        0
    );
    ping(&mut peer, 904).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn empty_body_answers_not_supported_and_connection_stays_alive() {
    let f = fixture().await;
    let alice = user(1);
    let sid = f.add_session(&alice, "alice").await;
    let (task, mut peer) = f.connect(&sid);
    io::send_client_frame(
        &mut peer,
        &ClientFrame {
            request_id: 1000,
            body: None,
        },
    )
    .await
    .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 1000);
    assert_eq!(error_code(frame), ErrorCode::NotSupported);
    ping(&mut peer, 1200).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn social_bodies_work_without_negotiated_capabilities() {
    let f = fixture().await;
    let alice = user(1);
    let sid = f.add_session(&alice, "alice").await;
    assert!(
        f.state
            .sessions
            .read()
            .await
            .get(&sid)
            .unwrap()
            .capabilities
            .is_empty()
    );
    let (task, mut peer) = f.connect(&sid);
    let frame = send(&mut peer, 905, Body::ListFriends(v5::ListFriends {})).await;
    assert!(matches!(
        frame.body,
        Some(v5::server_frame::Body::ListFriendsResult(_))
    ));
    ping(&mut peer, 906).await;
    stop(task, peer).await;
    f.cleanup().await;
}
