#[tokio::test]
async fn old_chains_and_attempts_with_spent_tries_lose_the_reserve() -> anyhow::Result<()> {
    let h = harness_with(reserve_limits(), false, true).await?;
    let browser = start(&h, "a@example.com").await?;
    sqlx::query("UPDATE email_attempts SET failures=5")
        .execute(&h.state.database)
        .await
        .unwrap();
    assert_eq!(
        resend(&h, &browser, "a@example.com").await?.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    sqlx::query("UPDATE email_attempts SET failures=0, chain_started=chain_started-3600")
        .execute(&h.state.database)
        .await
        .unwrap();
    assert_eq!(
        resend(&h, &browser, "a@example.com").await?.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    Ok(())
}

#[tokio::test]
async fn parallel_resends_claim_a_live_attempt_only_once() -> anyhow::Result<()> {
    let h = harness_with(reserve_limits(), false, true).await?;
    let browser = start(&h, "a@example.com").await?;
    let mut tasks = Vec::new();
    for _ in 0..6 {
        let app = h.app.clone();
        let browser = browser.clone();
        tasks.push(tokio::spawn(async move {
            let mut request = post("/v1/auth/email/start", json!({"email": "a@example.com"}));
            request.cookie = Some(&browser);
            send(&app, request.request())
                .await
                .expect("request helper failed")
                .0
        }));
    }
    let mut accepted = 0;
    for task in tasks {
        if task.await.unwrap() == StatusCode::ACCEPTED {
            accepted += 1;
        }
    }
    assert_eq!(accepted, 1);
    assert_eq!(h.mail.count()?, 2);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM email_attempts")
            .fetch_one(&h.state.database)
            .await
            .unwrap(),
        1
    );
    Ok(())
}
