#[tokio::test]
async fn capability_follows_configuration_and_disabled_endpoints_refuse() -> anyhow::Result<()> {
    let enabled = harness().await?;
    let disabled = harness_with(relaxed(), false, false).await?;
    for (h, expected) in [(&enabled, "enabled"), (&disabled, "not_enabled")] {
        let (_, _, body) = send(
            &h.app,
            Request::builder().uri("/v1/info").body(Body::empty()),
        )
        .await?;
        let info: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(info["capabilities"]["email_auth"], expected);
        assert_eq!(info["smtp"]["public_send_endpoint"], false);
    }
    let (status, ..) = send(
        &disabled.app,
        post("/v1/auth/email/start", json!({"email": "a@example.com"})).request(),
    )
    .await?;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(disabled.mail.count()?, 0);
    Ok(())
}

#[tokio::test]
async fn email_never_merges_with_a_github_account() -> anyhow::Result<()> {
    let h = harness().await?;
    let github = store::upsert_identity(
        &h.state.database,
        &GitHubProfile {
            id: 77,
            login: "same-person".into(),
            name: Some("Same Person".into()),
            avatar_url: None,
        },
    )
    .await
    .unwrap();
    let browser = start(&h, "same-person@example.com").await?;
    let code = h.mail.last_code()?;
    let (_, _, body) = verify(&h, Some(&browser), "same-person@example.com", &code).await?;
    let json: Value = serde_json::from_str(&body).unwrap();
    assert_ne!(json["user"]["user_id"].as_str().unwrap(), github.user_id);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM accounts")
            .fetch_one(&h.state.database)
            .await
            .unwrap(),
        2
    );
    Ok(())
}

#[tokio::test]
async fn new_login_replaces_an_existing_session() -> anyhow::Result<()> {
    let h = harness().await?;
    let user = store::upsert_email_identity(&h.state.database, "old@example.com")
        .await
        .unwrap();
    let (old, _) = store::create_session(&h.state.database, &user.user_id)
        .await
        .unwrap();
    let browser = start(&h, "new@example.com").await?;
    let code = h.mail.last_code()?;
    let mut request = post(
        "/v1/auth/email/verify",
        json!({"email": "new@example.com", "code": code}),
    );
    let cookie = format!("{browser}; __Host-vnox_session={old}");
    request.cookie = Some(&cookie);
    assert_eq!(send(&h.app, request.request()).await?.0, StatusCode::OK);
    assert!(
        store::get_session(&h.state.database, &old)
            .await
            .unwrap()
            .is_none()
    );
    Ok(())
}

#[tokio::test]
async fn expired_attempts_and_old_ledger_rows_are_pruned() -> anyhow::Result<()> {
    let h = harness().await?;
    start(&h, "a@example.com").await?;
    sqlx::query("UPDATE email_attempts SET expires_at=0")
        .execute(&h.state.database)
        .await
        .unwrap();
    sqlx::query("UPDATE email_send_log SET sent_at=0")
        .execute(&h.state.database)
        .await
        .unwrap();
    store::cleanup(&h.state.database).await.unwrap();
    for sql in [
        "SELECT COUNT(*) FROM email_attempts",
        "SELECT COUNT(*) FROM email_send_log",
    ] {
        let n: i64 = sqlx::query_scalar(sql)
            .fetch_one(&h.state.database)
            .await
            .unwrap();
        assert_eq!(n, 0, "{sql}");
    }
    Ok(())
}

#[tokio::test]
async fn ipv6_sources_are_limited_per_slash_64() -> anyhow::Result<()> {
    let h = harness_with(
        EmailLimits {
            address_cooldown: 0,
            per_address_hour: 100,
            per_source_hour: 2,
            global_hour: 100,
            global_resend_reserve: 0,
        },
        false,
        true,
    )
    .await?;
    let go = |i: usize, ip: &'static str| {
        let app = h.app.clone();
        async move {
            let mut request = post(
                "/v1/auth/email/start",
                json!({"email": format!("v6user{i}@example.com")}),
            );
            request.ip = ip;
            send(&app, request.request())
                .await
                .expect("request helper failed")
                .0
        }
    };
    assert_eq!(go(0, "2001:db8:1:2::1").await, StatusCode::ACCEPTED);
    assert_eq!(
        go(1, "2001:db8:1:2:ffff:aaaa:bbbb:cccc").await,
        StatusCode::ACCEPTED
    );
    assert_eq!(
        go(2, "2001:db8:1:2:1234::9").await,
        StatusCode::TOO_MANY_REQUESTS
    );
    // A different /64 has its own budget; mapped IPv4 shares the IPv4 bucket.
    assert_eq!(go(3, "2001:db8:1:3::1").await, StatusCode::ACCEPTED);
    assert_eq!(go(4, "::ffff:192.0.2.9").await, StatusCode::ACCEPTED);
    assert_eq!(go(5, "192.0.2.9").await, StatusCode::ACCEPTED);
    assert_eq!(
        go(6, "::ffff:192.0.2.9").await,
        StatusCode::TOO_MANY_REQUESTS
    );
    Ok(())
}

#[tokio::test]
async fn global_reserve_serves_only_resends_from_a_live_attempt() -> anyhow::Result<()> {
    let h = harness_with(
        EmailLimits {
            address_cooldown: 0,
            per_address_hour: 100,
            per_source_hour: 100,
            global_hour: 2,
            global_resend_reserve: 2,
        },
        false,
        true,
    )
    .await?;
    let browser = start(&h, "a@example.com").await?;
    start(&h, "b@example.com").await?;
    // Fresh starts are now refused, including with a bogus or missing browser cookie.
    let fresh = post("/v1/auth/email/start", json!({"email": "c@example.com"}));
    assert_eq!(
        send(&h.app, fresh.request()).await?.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    let mut bogus = post("/v1/auth/email/start", json!({"email": "c@example.com"}));
    let stranger = format!("__Host-vnox_email={}", "cd".repeat(32));
    bogus.cookie = Some(&stranger);
    assert_eq!(
        send(&h.app, bogus.request()).await?.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    // A browser mid sign-in can still resend from the reserve, until it is used up.
    let mut resend = post("/v1/auth/email/start", json!({"email": "a@example.com"}));
    resend.cookie = Some(&browser);
    let (status, cookies, _) = send(&h.app, resend.request()).await?;
    assert_eq!(status, StatusCode::ACCEPTED);
    let browser = pair(&cookies, "__Host-vnox_email")?;
    let mut resend = post("/v1/auth/email/start", json!({"email": "a@example.com"}));
    resend.cookie = Some(&browser);
    assert_eq!(
        send(&h.app, resend.request()).await?.0,
        StatusCode::ACCEPTED
    );
    let mut resend = post("/v1/auth/email/start", json!({"email": "a@example.com"}));
    resend.cookie = Some(&browser);
    let (status, cookies, _) = send(&h.app, resend.request()).await?;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(cookies.is_empty());
    Ok(())
}

fn reserve_limits() -> EmailLimits {
    EmailLimits {
        address_cooldown: 0,
        per_address_hour: 1000,
        per_source_hour: 1000,
        global_hour: 1,
        global_resend_reserve: 100,
    }
}

async fn resend(
    h: &Harness,
    cookie: &str,
    email: &str,
) -> anyhow::Result<(StatusCode, Vec<String>)> {
    let mut request = post("/v1/auth/email/start", json!({"email": email}));
    request.cookie = Some(cookie);
    let (status, cookies, _) = send(&h.app, request.request()).await?;
    Ok((status, cookies))
}

#[tokio::test]
async fn reserve_is_not_available_for_a_different_address() -> anyhow::Result<()> {
    let h = harness_with(reserve_limits(), false, true).await?;
    let browser = start(&h, "a@example.com").await?;
    // The normal budget (1) is spent. A live attempt for a@ must not open the reserve
    // for sending to anyone else.
    assert_eq!(
        resend(&h, &browser, "victim@example.com").await?.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        resend(&h, &browser, "a@example.com").await?.0,
        StatusCode::ACCEPTED
    );
    assert_eq!(h.mail.count()?, 2);
    Ok(())
}

#[tokio::test]
async fn resend_chain_is_bounded() -> anyhow::Result<()> {
    let h = harness_with(reserve_limits(), false, true).await?;
    let mut browser = start(&h, "a@example.com").await?;
    for i in 0..3 {
        let (status, cookies) = resend(&h, &browser, "a@example.com").await?;
        assert_eq!(status, StatusCode::ACCEPTED, "resend {i}");
        browser = pair(&cookies, "__Host-vnox_email")?;
    }
    // Reserve is still plentiful, but the chain has used its three resends.
    assert_eq!(
        resend(&h, &browser, "a@example.com").await?.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(h.mail.count()?, 4);
    // The refused request rolled back: the live attempt still verifies.
    let code = h.mail.last_code()?;
    assert_eq!(
        verify(&h, Some(&browser), "a@example.com", &code).await?.0,
        StatusCode::OK
    );
    Ok(())
}
