#[tokio::test]
async fn full_flow_creates_neutral_account_and_session() -> anyhow::Result<()> {
    let h = harness().await?;
    let (status, cookies, body) = send(
        &h.app,
        post(
            "/v1/auth/email/start",
            json!({"email": "  Alice.Secret@Example.COM "}),
        )
        .request(),
    )
    .await?;
    assert_eq!(status, StatusCode::ACCEPTED);
    let browser_cookie = cookies
        .iter()
        .find(|c| c.starts_with("__Host-vnox_email="))
        .unwrap();
    for attribute in [
        "Secure",
        "HttpOnly",
        "SameSite=Lax",
        "Path=/",
        "Max-Age=600",
    ] {
        assert!(browser_cookie.contains(attribute), "{attribute}");
    }
    assert!(!browser_cookie.contains("Domain"));
    let browser = pair(&cookies, "__Host-vnox_email")?;
    let code = h.mail.last_code()?;
    // The code reaches the user only by mail, never in any part of the HTTP response.
    assert!(!body.contains(&code));
    assert!(!cookies.iter().any(|c| c.contains(&code)));
    {
        let sent = h.mail.sent.lock().unwrap();
        assert_eq!(sent[0].0, "alice.secret@example.com");
        // Only the bare site origin appears (footer); no link carries a path, query or code.
        let html = &sent[0].1.html;
        assert_eq!(html.matches("href=\"").count(), 1);
        assert!(html.contains(&format!("href=\"{ORIGIN}\"")));
        for url in sent[0]
            .1
            .text
            .split_whitespace()
            .filter(|w| w.starts_with("http"))
        {
            assert_eq!(url, ORIGIN);
        }
        assert!(
            !html.contains(&format!("{ORIGIN}/")) || html.contains("/assets/vnox-mark-email.png")
        );
    }
    // Only keyed MACs are stored.
    let row: (String, String) = sqlx::query_as("SELECT email_mac,code_mac FROM email_attempts")
        .fetch_one(&h.state.database)
        .await
        .unwrap();
    assert_ne!(row.1, store::hash(&code));
    assert_ne!(row.1, code);
    assert!(!row.0.contains("alice"));
    let (status, cookies, body) =
        verify(&h, Some(&browser), "alice.secret@example.com ", &code).await?;
    assert_eq!(status, StatusCode::OK, "{body}");
    let session_cookie = cookies
        .iter()
        .find(|c| c.starts_with("__Host-vnox_session="))
        .unwrap();
    for attribute in [
        "Secure",
        "HttpOnly",
        "SameSite=Lax",
        "Path=/",
        "Max-Age=604800",
    ] {
        assert!(session_cookie.contains(attribute), "{attribute}");
    }
    let json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["authenticated"], true);
    let initial_name = json["user"]["display_name"].as_str().unwrap();
    let (word, digits) = initial_name.rsplit_once('_').unwrap();
    assert!(word.chars().all(|c| ('а'..='я').contains(&c) || c == 'ё'));
    assert_eq!(digits.len(), 4);
    assert!(digits.bytes().all(|c| c.is_ascii_digit()));
    assert_eq!(json["onboarding_pending"], true);
    let handle = json["user"]["handle"].as_str().unwrap();
    assert!(handle.starts_with("u_") && !handle.contains("alice"));
    assert!(!body.to_lowercase().contains("alice"));
    assert!(!json["csrf_token"].as_str().unwrap().is_empty());
    // The same session endpoint now reports the user, with the same format.
    let (status, _, session_body) = send(
        &h.app,
        Request::builder()
            .uri("/v1/auth/session")
            .header("cookie", pair(&cookies, "__Host-vnox_session")?)
            .body(Body::empty()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let session: Value = serde_json::from_str(&session_body).unwrap();
    assert_eq!(session, json);
    let identity: (String, String) =
        sqlx::query_as("SELECT provider,subject FROM external_identities")
            .fetch_one(&h.state.database)
            .await
            .unwrap();
    assert_eq!(
        identity,
        ("email".into(), "alice.secret@example.com".into())
    );
    let ttl: i64 = sqlx::query_scalar("SELECT expires_at-created_at FROM web_sessions")
        .fetch_one(&h.state.database)
        .await
        .unwrap();
    assert_eq!(ttl, 7 * 24 * 60 * 60);
    // Same address signs in again to the same account.
    let again = start(&h, "ALICE.secret@example.com").await?;
    let code = h.mail.last_code()?;
    let (_, _, body) = verify(&h, Some(&again), "alice.secret@example.com", &code).await?;
    let second: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(second["user"]["user_id"], json["user"]["user_id"]);
    Ok(())
}

#[tokio::test]
async fn wrong_code_is_rejected_and_attempts_are_exhausted() -> anyhow::Result<()> {
    let h = harness().await?;
    let browser = start(&h, "a@example.com").await?;
    let code = h.mail.last_code()?;
    let wrong = if code == "00000000" {
        "11111111"
    } else {
        "00000000"
    };
    for _ in 0..4 {
        let (status, cookies, body) = verify(&h, Some(&browser), "a@example.com", wrong).await?;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("invalid_code"));
        assert!(!cookies.iter().any(|c| c.starts_with("__Host-vnox_session")));
    }
    // The fifth try uses the last allowed attempt; a wrong guess burns it ...
    let (status, ..) = verify(&h, Some(&browser), "a@example.com", wrong).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // ... so even the correct code is now refused, with the same answer.
    let (status, _, body) = verify(&h, Some(&browser), "a@example.com", &code).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("invalid_code"));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM accounts")
            .fetch_one(&h.state.database)
            .await
            .unwrap(),
        0
    );
    Ok(())
}

#[tokio::test]
async fn correct_code_still_works_after_some_failures() -> anyhow::Result<()> {
    let h = harness().await?;
    let browser = start(&h, "a@example.com").await?;
    let code = h.mail.last_code()?;
    let wrong = if code == "00000000" {
        "11111111"
    } else {
        "00000000"
    };
    for _ in 0..4 {
        verify(&h, Some(&browser), "a@example.com", wrong).await?;
    }
    let (status, ..) = verify(&h, Some(&browser), "a@example.com", &code).await?;
    assert_eq!(status, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn code_is_single_use_and_wrong_address_does_not_pass() -> anyhow::Result<()> {
    let h = harness().await?;
    let browser = start(&h, "a@example.com").await?;
    let code = h.mail.last_code()?;
    let (status, ..) = verify(&h, Some(&browser), "other@example.com", &code).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, ..) = verify(&h, Some(&browser), "a@example.com", &code).await?;
    assert_eq!(status, StatusCode::OK);
    let (status, ..) = verify(&h, Some(&browser), "a@example.com", &code).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "replay");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM email_attempts")
            .fetch_one(&h.state.database)
            .await
            .unwrap(),
        0
    );
    Ok(())
}

#[tokio::test]
async fn parallel_redemption_of_one_code_has_exactly_one_winner() -> anyhow::Result<()> {
    let h = harness().await?;
    let browser = start(&h, "a@example.com").await?;
    let code = h.mail.last_code()?;
    let results = futures_join(
        (0..4)
            .map(|_| {
                let app = h.app.clone();
                let browser = browser.clone();
                let code = code.clone();
                tokio::spawn(async move {
                    let mut request = post(
                        "/v1/auth/email/verify",
                        json!({"email": "a@example.com", "code": code}),
                    );
                    request.cookie = Some(&browser);
                    send(&app, request.request())
                        .await
                        .expect("request helper failed")
                        .0
                })
            })
            .collect(),
    )
    .await?;
    assert_eq!(results.iter().filter(|s| **s == StatusCode::OK).count(), 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM accounts")
            .fetch_one(&h.state.database)
            .await
            .unwrap(),
        1
    );
    Ok(())
}

async fn futures_join(
    handles: Vec<tokio::task::JoinHandle<StatusCode>>,
) -> anyhow::Result<Vec<StatusCode>> {
    let mut out = Vec::new();
    for handle in handles {
        out.push(handle.await?);
    }
    Ok(out)
}

#[tokio::test]
async fn expired_code_is_rejected() -> anyhow::Result<()> {
    let h = harness().await?;
    let browser = start(&h, "a@example.com").await?;
    let code = h.mail.last_code()?;
    sqlx::query("UPDATE email_attempts SET expires_at=0")
        .execute(&h.state.database)
        .await
        .unwrap();
    let (status, ..) = verify(&h, Some(&browser), "a@example.com", &code).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    Ok(())
}

#[tokio::test]
async fn code_is_bound_to_the_requesting_browser() -> anyhow::Result<()> {
    let h = harness().await?;
    let browser = start(&h, "a@example.com").await?;
    let code = h.mail.last_code()?;
    let stranger = format!("__Host-vnox_email={}", "ab".repeat(32));
    assert_eq!(
        verify(&h, None, "a@example.com", &code).await?.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        verify(&h, Some(&stranger), "a@example.com", &code).await?.0,
        StatusCode::BAD_REQUEST
    );
    // Strangers neither consumed the code nor spent its tries.
    assert_eq!(
        verify(&h, Some(&browser), "a@example.com", &code).await?.0,
        StatusCode::OK
    );
    Ok(())
}
