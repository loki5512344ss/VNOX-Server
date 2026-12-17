use crate::support::{fixture, send, stop, user};
use vnox_gateway::proto::v5::{
    self, PresenceActivityType, PresenceStatus, client_frame::Body, server_frame::Body as Out,
};

#[tokio::test]
async fn update_presence_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let sid = f.add_session(&alice, "alice").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        709,
        Body::UpdatePresence(v5::UpdatePresence {
            status: PresenceStatus::DoNotDisturb as i32,
            activity_type: PresenceActivityType::Playing as i32,
            activity_text: Some("chess".into()),
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::UpdatePresenceResult(_))));
    let stored = f.state.presences.read().await.get(&alice).cloned().unwrap();
    assert_eq!(stored.status, PresenceStatus::DoNotDisturb as i32);
    assert_eq!(stored.activity_type, PresenceActivityType::Playing as i32);
    assert_eq!(stored.activity_text.as_deref(), Some("chess"));
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn update_presence_unknown_status_falls_back_to_online() {
    let f = fixture().await;
    let alice = user(1);
    let sid = f.add_session(&alice, "alice").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(
        &mut peer,
        710,
        Body::UpdatePresence(v5::UpdatePresence {
            status: 999,
            activity_type: 999,
            activity_text: None,
        }),
    )
    .await;
    assert!(matches!(frame.body, Some(Out::UpdatePresenceResult(_))));
    let stored = f.state.presences.read().await.get(&alice).cloned().unwrap();
    assert_eq!(stored.status, PresenceStatus::Online as i32);
    assert_eq!(
        stored.activity_type,
        PresenceActivityType::Unspecified as i32
    );
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn sync_presence_pair_echoes_request_id() {
    let f = fixture().await;
    let alice = user(1);
    let bob = user(2);
    f.state.presences.write().await.insert(
        bob.clone(),
        v5::PresenceInfo {
            user_id: bob.clone(),
            nickname: "Bob".into(),
            status: PresenceStatus::Invisible as i32,
            activity_type: PresenceActivityType::Listening as i32,
            activity_text: Some("radio".into()),
        },
    );
    let sid = f.add_session(&alice, "alice").await;
    let (task, mut peer) = f.connect(&sid);
    let frame = send(&mut peer, 711, Body::SyncPresence(v5::SyncPresence {})).await;
    let Some(Out::SyncPresenceResult(r)) = frame.body else {
        panic!("expected SyncPresenceResult");
    };
    assert_eq!(r.presences.len(), 1);
    assert_eq!(r.presences[0].user_id, bob);
    assert_eq!(r.presences[0].status, PresenceStatus::Invisible as i32);
    stop(task, peer).await;
    f.cleanup().await;
}
