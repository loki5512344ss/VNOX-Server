use crate::{
    db,
    support::{fixture, send, stop, user},
};
use vnox_gateway::proto::v5::{
    self, PresenceActivityType, PresenceStatus, client_frame::Body, server_frame::Body as Out,
};

#[tokio::test]
async fn request_friend_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let sid = f.add_session(&alice, "alice").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        701,
        Body::RequestFriend(v5::RequestFriend {
            to_user_id: bob.clone(),
        }),
    )
    .await;
    let Some(Out::RequestFriendResult(r)) = frame.body else {
        panic!("expected RequestFriendResult");
    };
    assert_eq!(r.to_user_id, bob);
    assert_eq!(
        db::scalar(&f.state.storage, "SELECT COUNT(*) FROM friend_requests").await,
        1
    );
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn accept_friend_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    f.state
        .storage
        .create_friend_request(&alice, &bob)
        .await
        .unwrap();
    let sid = f.add_session(&bob, "bob").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        702,
        Body::AcceptFriend(v5::AcceptFriend {
            from_user_id: alice.clone(),
        }),
    )
    .await;
    let Some(Out::AcceptFriendResult(r)) = frame.body else {
        panic!("expected AcceptFriendResult");
    };
    assert_eq!(r.from_user_id, alice);
    assert!(f.state.storage.is_friend(&alice, &bob).await.unwrap());
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn decline_friend_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    f.state
        .storage
        .create_friend_request(&alice, &bob)
        .await
        .unwrap();
    let sid = f.add_session(&bob, "bob").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        703,
        Body::DeclineFriend(v5::DeclineFriend {
            from_user_id: alice.clone(),
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::DeclineFriendResult(_))));
    assert_eq!(
        db::scalar(
            &f.state.storage,
            "SELECT COUNT(*) FROM friend_requests WHERE status='DECLINED'"
        )
        .await,
        1
    );
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn remove_friend_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    f.state
        .storage
        .create_friend_request(&alice, &bob)
        .await
        .unwrap();
    f.state
        .storage
        .accept_friend_request(&alice, &bob)
        .await
        .unwrap();
    let sid = f.add_session(&alice, "alice").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        704,
        Body::RemoveFriend(v5::RemoveFriend {
            user_id: bob.clone(),
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::RemoveFriendResult(_))));
    assert!(!f.state.storage.is_friend(&alice, &bob).await.unwrap());
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn list_friends_pair_echoes_request_id_and_typed_status() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    f.state
        .storage
        .create_friend_request(&alice, &bob)
        .await
        .unwrap();
    f.state
        .storage
        .accept_friend_request(&alice, &bob)
        .await
        .unwrap();
    f.state.storage.upsert_user(&bob, "bob nick").await.unwrap();
    f.state.presences.write().await.insert(
        bob.clone(),
        v5::PresenceInfo {
            user_id: bob.clone(),
            nickname: "bob nick".into(),
            status: PresenceStatus::Idle as i32,
            activity_type: PresenceActivityType::Unspecified as i32,
            activity_text: None,
        },
    );
    let sid = f.add_session(&alice, "alice").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(&mut peer, 705, Body::ListFriends(v5::ListFriends {})).await;
    let Some(Out::ListFriendsResult(r)) = frame.body else {
        panic!("expected ListFriendsResult");
    };
    assert_eq!(r.friends.len(), 1);
    assert_eq!(r.friends[0].user_id, bob);
    assert_eq!(r.friends[0].nickname, "bob nick");
    assert_eq!(r.friends[0].status, PresenceStatus::Idle as i32);
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn block_user_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let sid = f.add_session(&alice, "alice").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        706,
        Body::BlockUser(v5::BlockUser {
            user_id: bob.clone(),
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::BlockUserResult(_))));
    assert!(f.state.storage.is_blocked(&alice, &bob).await.unwrap());
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn unblock_user_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    f.state.storage.block_user(&alice, &bob).await.unwrap();
    let sid = f.add_session(&alice, "alice").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        707,
        Body::UnblockUser(v5::UnblockUser {
            user_id: bob.clone(),
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::UnblockUserResult(_))));
    assert!(!f.state.storage.is_blocked(&alice, &bob).await.unwrap());
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn list_blocks_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    f.state.storage.block_user(&alice, &bob).await.unwrap();
    let sid = f.add_session(&alice, "alice").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(&mut peer, 708, Body::ListBlocks(v5::ListBlocks {})).await;
    let Some(Out::ListBlocksResult(r)) = frame.body else {
        panic!("expected ListBlocksResult");
    };
    assert_eq!(r.blocked, vec![bob]);
    stop(task, peer).await;
    f.cleanup().await;
}
