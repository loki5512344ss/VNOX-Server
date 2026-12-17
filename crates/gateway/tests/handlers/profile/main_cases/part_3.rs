#[tokio::test]
async fn forged_wrong_account_device_expired_and_older_profiles_cannot_downgrade_or_escape_visibility()
 {
    let (state, a, b, hidden, _voice) = fixture().await;
    let mut events = state.broadcast.subscribe();
    let accepted = proof(&[9; 32], now() - 1, "New Name", "/v1/avatars/new");
    apply(&state, &a, &accepted).await.unwrap();
    let event = events.try_recv().unwrap();
    assert!(may_deliver(&state, &b, match &event.data { crate::net::outbound::ServerMessage::ProfileUpdatedEvent(event) => event, _ => panic!("profile event expected") }).await);
    assert!(!may_deliver(&state, &hidden, match &event.data { crate::net::outbound::ServerMessage::ProfileUpdatedEvent(event) => event, _ => panic!("profile event expected") }).await);
    state.sessions.write().await.get_mut(&b).unwrap().channel_id = None;
    assert!(
        !may_deliver(&state, &b, match &event.data { crate::net::outbound::ServerMessage::ProfileUpdatedEvent(event) => event, _ => panic!("profile event expected") }).await,
        "queued event after access revocation is hidden"
    );
    let mut claims = account::tests::claims(&[9; 32], now());
    claims["subject"] = serde_json::json!(uuid::Uuid::new_v4().to_string());
    claims["display_name"] = serde_json::json!("Other");
    claims["avatar_url"] = serde_json::json!("/v1/avatars/other");
    let mut forged = accepted.clone();
    *forged.last_mut().unwrap() = b'!';
    for invalid in [
        account::tests::sign(claims),
        proof(&[8; 32], now(), "Other", "/v1/avatars/other"),
        proof(&[9; 32], now() - 1000, "Expired", "/v1/avatars/old"),
        forged,
    ] {
        assert!(apply(&state, &a, &invalid).await.is_err());
    }
    apply(
        &state,
        &a,
        &proof(&[9; 32], now() - 10, "Old Name", "/v1/avatars/old"),
    )
    .await
    .unwrap();
    assert_eq!(state.sessions.read().await[&a].nickname, "New Name");
    assert!(events.try_recv().is_err());
}
