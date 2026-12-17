use super::{
    ICE, MediaControl, OFFER, Runtime, START, STOP, SignalBudget, UNWATCH, WATCH, validate,
};

fn req(action: i32, id: &str) -> MediaControl {
    MediaControl {
        action,
        channel_id: "voice".into(),
        share_id: id.into(),
        ..Default::default()
    }
}
#[tokio::test]
async fn only_authorized_subscription_can_exchange_signals() {
    let runtime = Runtime::default();
    let members = ["publisher", "viewer", "other"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let id = uuid::Uuid::new_v4().to_string();
    runtime
        .apply("publisher", "owner-user", &req(START, &id), &members)
        .await
        .expect("start");
    let mut offer = req(OFFER, &id);
    offer.target_session_id = "viewer".into();
    offer.body = "v=0\r\n".into();
    assert!(
        runtime
            .apply("publisher", "owner-user", &offer, &members)
            .await
            .is_err()
    );
    runtime
        .apply("viewer", "viewer-user", &req(WATCH, &id), &members)
        .await
        .expect("watch");
    let routes = runtime
        .apply("publisher", "owner-user", &offer, &members)
        .await
        .expect("authorized offer");
    assert_eq!(routes[0].target, "viewer");
    assert_eq!(routes[0].event.sender_session_id, "publisher");
    assert_eq!(routes[0].event.publisher_user_id, "owner-user");
    assert!(
        runtime
            .apply("viewer", "viewer-user", &offer, &members)
            .await
            .is_err()
    );
    offer.action = ICE;
    offer.target_session_id = "publisher".into();
    assert!(
        runtime
            .apply("other", "other-user", &offer, &members)
            .await
            .is_err()
    );
    runtime
        .apply("viewer", "viewer-user", &req(UNWATCH, &id), &members)
        .await
        .expect("unwatch");
    assert!(
        runtime
            .apply("viewer", "viewer-user", &offer, &members)
            .await
            .is_err()
    );
    assert!(
        runtime
            .apply("viewer", "viewer-user", &req(STOP, &id), &members)
            .await
            .is_err()
    );
    runtime
        .apply("publisher", "owner-user", &req(STOP, &id), &members)
        .await
        .expect("stop");
    assert!(
        runtime
            .apply("viewer", "viewer-user", &req(WATCH, &id), &members)
            .await
            .is_err()
    );
}
#[test]
fn signalling_budget_bounds_bursts_and_refills() {
    let mut budget = SignalBudget {
        updated: std::time::Instant::now(),
        tokens: 64.0,
    };
    for _ in 0..64 {
        assert!(budget.consume());
    }
    assert!(!budget.consume());
    budget.updated = std::time::Instant::now() - std::time::Duration::from_secs(1);
    assert!(budget.consume());
    assert!(budget.tokens < 20.1);
}
#[test]
fn signalling_limits_reject_unbounded_data() {
    let mut signal = req(OFFER, &uuid::Uuid::new_v4().to_string());
    signal.body = "x".repeat(65_537);
    assert!(validate(&signal).is_err());
    signal.action = ICE;
    signal.body = "x".repeat(2049);
    assert!(validate(&signal).is_err());
    signal.body.clear();
    signal.mline_index = 3;
    assert!(validate(&signal).is_err());
}
