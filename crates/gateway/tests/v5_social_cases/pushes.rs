use crate::support::{fixture, push, send, stop, user};
use vnox_gateway::proto::v5::{
    self, FriendEventType, PresenceStatus, client_frame::Body, server_frame::Body as Out,
};

async fn dm_fixture() -> (crate::support::Fixture, String, String, String, String) {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let alice_sid = f.add_session(&alice, "alice").await;
    let bob_sid = f.add_session(&bob, "bob").await;
    let (dm_id, _) = f
        .state
        .storage
        .find_or_create_dm(&alice, &bob)
        .await
        .unwrap();
    (f, alice_sid, bob_sid, alice, dm_id)
}

#[tokio::test]
async fn send_dm_pushes_dm_message_event_to_recipient_with_zero_request_id() {
    let (f, alice_sid, bob_sid, alice, dm_id) = dm_fixture().await;
    let (alice_task, mut alice_peer) = f.connect(&alice_sid);
    let (bob_task, mut bob_peer) = f.connect(&bob_sid);
    let frame = send(
        &mut alice_peer,
        801,
        Body::SendDm(v5::SendDm {
            dm_id: dm_id.clone(),
            content: "hello".into(),
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::SendDmResult(_))));
    let event = push(&mut bob_peer).await;
    let Some(Out::DmMessageEvent(e)) = event.body else {
        panic!("expected DmMessageEvent");
    };
    assert_eq!(e.dm_id, dm_id);
    assert_eq!(e.sender_id, alice);
    assert_eq!(e.content, "hello");
    stop(alice_task, alice_peer).await;
    stop(bob_task, bob_peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn exchange_e2ee_key_pushes_event_to_recipient_with_zero_request_id() {
    let (f, alice_sid, bob_sid, _alice, dm_id) = dm_fixture().await;
    let (alice_task, mut alice_peer) = f.connect(&alice_sid);
    let (bob_task, mut bob_peer) = f.connect(&bob_sid);
    let frame = send(
        &mut alice_peer,
        802,
        Body::ExchangeE2eeDmKey(v5::ExchangeE2eeDmKey {
            dm_id: dm_id.clone(),
            e2ee_public_key: vec![3; 32],
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::ExchangeE2eeDmKeyResult(_))));
    let event = push(&mut bob_peer).await;
    let Some(Out::E2eeDmKeyExchangeEvent(e)) = event.body else {
        panic!("expected E2eeDmKeyExchangeEvent");
    };
    assert_eq!(e.dm_id, dm_id);
    assert_eq!(e.e2ee_public_key, vec![3; 32]);
    stop(alice_task, alice_peer).await;
    stop(bob_task, bob_peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn ack_e2ee_key_pushes_ack_event_to_recipient_with_zero_request_id() {
    let (f, alice_sid, bob_sid, _alice, dm_id) = dm_fixture().await;
    let (alice_task, mut alice_peer) = f.connect(&alice_sid);
    let (bob_task, mut bob_peer) = f.connect(&bob_sid);
    let frame = send(
        &mut alice_peer,
        803,
        Body::AckE2eeDmKeyExchange(v5::AckE2eeDmKeyExchange {
            dm_id: dm_id.clone(),
        }),
    )
    .await;
    assert!(matches!(
        frame.body,
        Some(Out::AckE2eeDmKeyExchangeResult(_))
    ));
    let event = push(&mut bob_peer).await;
    let Some(Out::E2eeDmKeyExchangeAckEvent(e)) = event.body else {
        panic!("expected E2eeDmKeyExchangeAckEvent");
    };
    assert_eq!(e.dm_id, dm_id);
    stop(alice_task, alice_peer).await;
    stop(bob_task, bob_peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn send_e2ee_dm_pushes_message_event_to_recipient_with_zero_request_id() {
    let (f, alice_sid, bob_sid, alice, dm_id) = dm_fixture().await;
    let (alice_task, mut alice_peer) = f.connect(&alice_sid);
    let (bob_task, mut bob_peer) = f.connect(&bob_sid);
    let frame = send(
        &mut alice_peer,
        804,
        Body::SendE2eeDm(v5::SendE2eeDm {
            dm_id: dm_id.clone(),
            ciphertext: vec![5; 16],
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::SendE2eeDmResult(_))));
    let event = push(&mut bob_peer).await;
    let Some(Out::E2eeDmMessageEvent(e)) = event.body else {
        panic!("expected E2eeDmMessageEvent");
    };
    assert_eq!(e.dm_id, dm_id);
    assert_eq!(e.sender_id, alice);
    assert_eq!(e.ciphertext, vec![5; 16]);
    stop(alice_task, alice_peer).await;
    stop(bob_task, bob_peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn friend_events_are_pushed_to_target_with_zero_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let alice_sid = f.add_session(&alice, "alice").await;
    let bob_sid = f.add_session(&bob, "bob").await;
    let (alice_task, mut alice_peer) = f.connect(&alice_sid);
    let (bob_task, mut bob_peer) = f.connect(&bob_sid);
    let frame = send(
        &mut alice_peer,
        805,
        Body::RequestFriend(v5::RequestFriend {
            to_user_id: bob.clone(),
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::RequestFriendResult(_))));
    let event = push(&mut bob_peer).await;
    let Some(Out::FriendEvent(e)) = event.body else {
        panic!("expected FriendEvent");
    };
    assert_eq!(e.event, FriendEventType::RequestReceived as i32);
    assert_eq!(e.user_id, alice);
    assert_eq!(e.nickname.as_deref(), Some("alice"));

    let frame = send(
        &mut bob_peer,
        806,
        Body::AcceptFriend(v5::AcceptFriend {
            from_user_id: alice.clone(),
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::AcceptFriendResult(_))));
    let event = push(&mut alice_peer).await;
    let Some(Out::FriendEvent(e)) = event.body else {
        panic!("expected FriendEvent");
    };
    assert_eq!(e.event, FriendEventType::RequestAccepted as i32);
    assert_eq!(e.user_id, bob);
    assert_eq!(e.nickname.as_deref(), Some("bob"));
    stop(alice_task, alice_peer).await;
    stop(bob_task, bob_peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn update_presence_pushes_presence_event_to_other_sessions_with_zero_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let alice_sid = f.add_session(&alice, "alice").await;
    let bob_sid = f.add_session(&bob, "bob").await;
    let (alice_task, mut alice_peer) = f.connect(&alice_sid);
    let (bob_task, mut bob_peer) = f.connect(&bob_sid);
    let frame = send(
        &mut alice_peer,
        807,
        Body::UpdatePresence(v5::UpdatePresence {
            status: PresenceStatus::Online as i32,
            activity_type: 0,
            activity_text: None,
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::UpdatePresenceResult(_))));
    let event = push(&mut bob_peer).await;
    let Some(Out::PresenceEvent(e)) = event.body else {
        panic!("expected PresenceEvent");
    };
    assert_eq!(e.user_id, alice);
    assert_eq!(e.status, PresenceStatus::Online as i32);
    assert_eq!(
        crate::support::ping(&mut alice_peer, 808).await.timestamp,
        42
    );
    stop(alice_task, alice_peer).await;
    stop(bob_task, bob_peer).await;
    f.cleanup().await;
}
