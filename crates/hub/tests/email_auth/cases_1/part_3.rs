#[tokio::test]
async fn resend_replaces_the_previous_code_of_that_browser() -> anyhow::Result<()> {
    let h = harness().await?;
    let first_browser = start(&h, "a@example.com").await?;
    let first = h.mail.last_code()?;
    let mut request = post("/v1/auth/email/start", json!({"email": "a@example.com"}));
    request.cookie = Some(&first_browser);
    let (status, cookies, _) = send(&h.app, request.request()).await?;
    assert_eq!(status, StatusCode::ACCEPTED);
    let second_browser = pair(&cookies, "__Host-vnox_email")?;
    let second = h.mail.last_code()?;
    assert_eq!(h.mail.count()?, 2);
    if first != second {
        assert_eq!(
            verify(&h, Some(&first_browser), "a@example.com", &first)
                .await?
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        verify(&h, Some(&second_browser), "a@example.com", &second)
            .await?
            .0,
        StatusCode::OK
    );
    Ok(())
}

#[tokio::test]
async fn start_responds_identically_for_existing_and_new_addresses() -> anyhow::Result<()> {
    let h = harness().await?;
    let browser = start(&h, "known@example.com").await?;
    let code = h.mail.last_code()?;
    assert_eq!(
        verify(&h, Some(&browser), "known@example.com", &code)
            .await?
            .0,
        StatusCode::OK
    );
    let mut shapes = Vec::new();
    for address in ["known@example.com", "stranger@example.com"] {
        let (status, cookies, body) = send(
            &h.app,
            post("/v1/auth/email/start", json!({"email": address})).request(),
        )
        .await?;
        let attributes: Vec<String> = cookies
            .iter()
            .map(|c| c.split_once('=').unwrap().0.to_owned() + &c[c.find(';').unwrap()..])
            .collect();
        shapes.push((status, body, attributes));
    }
    assert_eq!(shapes[0], shapes[1]);
    assert_eq!(shapes[0].0, StatusCode::ACCEPTED);
    // Both addresses really did receive a code message.
    assert_eq!(h.mail.count()?, 3);
    Ok(())
}

#[tokio::test]
async fn start_rejects_bad_addresses_and_cross_site_or_malformed_requests() -> anyhow::Result<()> {
    let h = harness().await?;
    for bad in [
        "",
        "no-at",
        "a@b",
        "a b@example.com",
        "x@y.com\r\nBcc: z@y.com",
    ] {
        let (status, cookies, body) = send(
            &h.app,
            post("/v1/auth/email/start", json!({"email": bad})).request(),
        )
        .await?;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("invalid_email"));
        assert!(cookies.is_empty());
    }
    let mut request = post("/v1/auth/email/start", json!({"email": "a@example.com"}));
    request.origin = None;
    assert_eq!(
        send(&h.app, request.request()).await?.0,
        StatusCode::FORBIDDEN
    );
    let mut request = post("/v1/auth/email/start", json!({"email": "a@example.com"}));
    request.origin = Some("https://evil.example");
    assert_eq!(
        send(&h.app, request.request()).await?.0,
        StatusCode::FORBIDDEN
    );
    let mut request = post(
        "/v1/auth/email/verify",
        json!({"email": "a@example.com", "code": "12345678"}),
    );
    request.origin = Some("https://evil.example");
    assert_eq!(
        send(&h.app, request.request()).await?.0,
        StatusCode::FORBIDDEN
    );
    // Form posts, unknown fields and oversized bodies never reach the handler logic.
    let form = Request::builder()
        .method("POST")
        .uri("/v1/auth/email/start")
        .header("origin", ORIGIN)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from("email=a@example.com"));
    assert_eq!(send(&h.app, form).await?.0, StatusCode::BAD_REQUEST);
    let extra = post(
        "/v1/auth/email/start",
        json!({"email": "a@example.com", "x": 1}),
    );
    assert_eq!(
        send(&h.app, extra.request()).await?.0,
        StatusCode::BAD_REQUEST
    );
    let big = post("/v1/auth/email/start", json!({"email": "a".repeat(5000)}));
    assert_eq!(
        send(&h.app, big.request()).await?.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(h.mail.count()?, 0);
    // Malformed code shape is refused before touching any attempt.
    let browser = start(&h, "a@example.com").await?;
    for bad in ["1234567", "123456789", "1234abcd", "１２３４５６７８"] {
        assert_eq!(
            verify(&h, Some(&browser), "a@example.com", bad).await?.0,
            StatusCode::BAD_REQUEST
        );
    }
    let failures: i64 = sqlx::query_scalar("SELECT failures FROM email_attempts")
        .fetch_one(&h.state.database)
        .await
        .unwrap();
    assert_eq!(failures, 0);
    Ok(())
}

#[tokio::test]
async fn address_cooldown_and_hourly_limits() -> anyhow::Result<()> {
    let h = harness_with(EmailLimits::default(), false, true).await?;
    start(&h, "a@example.com").await?;
    let (status, ..) = send(
        &h.app,
        post("/v1/auth/email/start", json!({"email": "A@Example.com"})).request(),
    )
    .await?;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "cooldown applies to the normalized address"
    );
    assert_eq!(h.mail.count()?, 1);
    // Hourly cap: pretend the earlier sends happened a few minutes ago.
    sqlx::query("UPDATE email_send_log SET sent_at=sent_at-120")
        .execute(&h.state.database)
        .await
        .unwrap();
    for i in 0..4 {
        let (status, ..) = send(
            &h.app,
            post("/v1/auth/email/start", json!({"email": "a@example.com"})).request(),
        )
        .await?;
        assert_eq!(status, StatusCode::ACCEPTED, "send {i}");
        sqlx::query("UPDATE email_send_log SET sent_at=sent_at-120")
            .execute(&h.state.database)
            .await
            .unwrap();
    }
    let (status, ..) = send(
        &h.app,
        post("/v1/auth/email/start", json!({"email": "a@example.com"})).request(),
    )
    .await?;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(h.mail.count()?, 5);
    Ok(())
}

#[tokio::test]
async fn source_and_global_limits() -> anyhow::Result<()> {
    let h = harness_with(
        EmailLimits {
            address_cooldown: 0,
            per_address_hour: 100,
            per_source_hour: 3,
            global_hour: 5,
            global_resend_reserve: 0,
        },
        false,
        true,
    )
    .await?;
    let attempt = |i: usize, ip: &'static str| {
        let app = h.app.clone();
        async move {
            let mut request = post(
                "/v1/auth/email/start",
                json!({"email": format!("user{i}@example.com")}),
            );
            request.ip = ip;
            send(&app, request.request())
                .await
                .expect("request helper failed")
                .0
        }
    };
    for i in 0..3 {
        assert_eq!(attempt(i, "203.0.113.1").await, StatusCode::ACCEPTED);
    }
    assert_eq!(
        attempt(3, "203.0.113.1").await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(attempt(4, "203.0.113.2").await, StatusCode::ACCEPTED);
    assert_eq!(attempt(5, "203.0.113.2").await, StatusCode::ACCEPTED);
    assert_eq!(
        attempt(6, "203.0.113.3").await,
        StatusCode::TOO_MANY_REQUESTS,
        "global budget"
    );
    assert_eq!(h.mail.count()?, 5);
    Ok(())
}

#[tokio::test]
async fn source_hashes_not_addresses_are_ledgered() -> anyhow::Result<()> {
    let h = harness().await?;
    start(&h, "private.person@example.com").await?;
    let row: (String, String) = sqlx::query_as("SELECT email_mac,source_mac FROM email_send_log")
        .fetch_one(&h.state.database)
        .await
        .unwrap();
    assert!(!row.0.contains("private") && !row.1.contains("198.51"));
    assert_eq!(row.0.len(), 64);
    Ok(())
}

#[tokio::test]
async fn delivery_failure_reports_unavailable_and_leaves_no_attempt() -> anyhow::Result<()> {
    let h = harness_with(relaxed(), true, true).await?;
    let (status, cookies, _) = send(
        &h.app,
        post("/v1/auth/email/start", json!({"email": "a@example.com"})).request(),
    )
    .await?;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(cookies.is_empty());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM email_attempts")
            .fetch_one(&h.state.database)
            .await
            .unwrap(),
        0
    );
    Ok(())
}
