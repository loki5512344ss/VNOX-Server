use crate::{
    db,
    support::{fixture, ping, send, stop, user},
};
use vnox_gateway::proto::v5::{self, client_frame::Body, server_frame::Body as Out};

#[tokio::test]
async fn start_dm_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let sid = f.add_session(&alice, "alice").await;
    let bob_actor = db::Phase1Actor {
        account_id: db::account(),
        device_id: bob.clone(),
    };
    db::register(&f.state.storage, &bob_actor).await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        601,
        Body::StartDm(v5::StartDm {
            target_user_id: bob.clone(),
        }),
    )
    .await;
    let Some(Out::StartDmResult(r)) = frame.body else {
        panic!("expected StartDmResult");
    };
    assert!(!r.dm_id.is_empty());
    assert_eq!(r.other_user_id, bob);
    assert_eq!(r.other_account_id, bob_actor.account_id);
    assert!(r.messages.is_empty());
    assert_eq!(r.unread_count, 0);
    ping(&mut peer, 602).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn send_dm_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let sid = f.add_session(&alice, "alice").await;
    let (dm_id, _) = f
        .state
        .storage
        .find_or_create_dm(&alice, &bob)
        .await
        .unwrap();
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        603,
        Body::SendDm(v5::SendDm {
            dm_id: dm_id.clone(),
            content: "hello".into(),
        }),
    )
    .await;
    let Some(Out::SendDmResult(r)) = frame.body else {
        panic!("expected SendDmResult");
    };
    assert_eq!(r.dm_id, dm_id);
    assert_eq!(r.sender_id, alice);
    assert_eq!(r.content, "hello");
    assert!(r.timestamp > 0);
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn get_dm_history_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let sid = f.add_session(&alice, "alice").await;
    let (dm_id, _) = f
        .state
        .storage
        .find_or_create_dm(&alice, &bob)
        .await
        .unwrap();
    f.state
        .storage
        .save_dm_message(&dm_id, &alice, "one")
        .await
        .unwrap();
    f.state
        .storage
        .save_dm_message(&dm_id, &bob, "two")
        .await
        .unwrap();
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        604,
        Body::GetDmHistory(v5::GetDmHistory {
            dm_id: dm_id.clone(),
            search_query: None,
            limit: Some(10),
        }),
    )
    .await;
    let Some(Out::GetDmHistoryResult(r)) = frame.body else {
        panic!("expected GetDmHistoryResult");
    };
    assert_eq!(r.dm_id, dm_id);
    assert_eq!(r.messages.len(), 2);
    assert_eq!(r.messages[0].content, "one");
    assert_eq!(r.messages[1].content, "two");
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn ack_dm_read_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let sid = f.add_session(&alice, "alice").await;
    let (dm_id, _) = f
        .state
        .storage
        .find_or_create_dm(&alice, &bob)
        .await
        .unwrap();
    db::sql(
        &f.state.storage,
        "UPDATE direct_messages SET unread_count_1=5,unread_count_2=7",
    )
    .await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        605,
        Body::AckDmRead(v5::AckDmRead {
            dm_id: dm_id.clone(),
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::AckDmReadResult(_))));
    assert_eq!(
        db::scalar(
            &f.state.storage,
            "SELECT unread_count_1 FROM direct_messages"
        )
        .await,
        0
    );
    assert_eq!(
        db::scalar(
            &f.state.storage,
            "SELECT unread_count_2 FROM direct_messages"
        )
        .await,
        7
    );
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn exchange_e2ee_dm_key_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let sid = f.add_session(&alice, "alice").await;
    let (dm_id, _) = f
        .state
        .storage
        .find_or_create_dm(&alice, &bob)
        .await
        .unwrap();
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        606,
        Body::ExchangeE2eeDmKey(v5::ExchangeE2eeDmKey {
            dm_id: dm_id.clone(),
            e2ee_public_key: vec![4; 32],
        }),
    )
    .await;
    let Some(Out::ExchangeE2eeDmKeyResult(r)) = frame.body else {
        panic!("expected ExchangeE2eeDmKeyResult");
    };
    assert_eq!(r.dm_id, dm_id);
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn ack_e2ee_dm_key_exchange_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let sid = f.add_session(&alice, "alice").await;
    let (dm_id, _) = f
        .state
        .storage
        .find_or_create_dm(&alice, &bob)
        .await
        .unwrap();
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        607,
        Body::AckE2eeDmKeyExchange(v5::AckE2eeDmKeyExchange {
            dm_id: dm_id.clone(),
        }),
    )
    .await;
    assert!(matches!(
        frame.body,
        Some(Out::AckE2eeDmKeyExchangeResult(_))
    ));
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn send_e2ee_dm_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let sid = f.add_session(&alice, "alice").await;
    let (dm_id, _) = f
        .state
        .storage
        .find_or_create_dm(&alice, &bob)
        .await
        .unwrap();
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        608,
        Body::SendE2eeDm(v5::SendE2eeDm {
            dm_id: dm_id.clone(),
            ciphertext: vec![9; 16],
        }),
    )
    .await;
    let Some(Out::SendE2eeDmResult(r)) = frame.body else {
        panic!("expected SendE2eeDmResult");
    };
    assert_eq!(r.dm_id, dm_id);
    assert_eq!(r.sender_id, alice);
    assert_eq!(r.ciphertext, vec![9; 16]);
    assert!(r.timestamp > 0);
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn get_e2ee_dm_history_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    let sid = f.add_session(&alice, "alice").await;
    let (dm_id, _) = f
        .state
        .storage
        .find_or_create_dm(&alice, &bob)
        .await
        .unwrap();
    f.state
        .storage
        .save_e2ee_dm_message(&dm_id, &alice, &[7; 8])
        .await
        .unwrap();
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        609,
        Body::GetE2eeDmHistory(v5::GetE2eeDmHistory {
            dm_id: dm_id.clone(),
            limit: Some(10),
        }),
    )
    .await;
    let Some(Out::GetE2eeDmHistoryResult(r)) = frame.body else {
        panic!("expected GetE2eeDmHistoryResult");
    };
    assert_eq!(r.dm_id, dm_id);
    assert_eq!(r.messages.len(), 1);
    assert_eq!(r.messages[0].ciphertext, vec![7; 8]);
    stop(task, peer).await;
    f.cleanup().await;
}
