#[tokio::test]
async fn given_reserved_state_when_authorizing_then_exact_parameters_without_injection()
-> anyhow::Result<()> {
    let fixture = Fixture::start(vec![]).await?;
    let provider = fixture.provider()?;
    let state = "opaque +&=%?# value";
    let url = provider.authorize(state, CHALLENGE);
    let pairs: Vec<_> = url.query_pairs().collect();
    for (key, value) in [
        ("existing", "kept"),
        ("response_type", "code"),
        ("client_id", "client +&=%"),
        (
            "redirect_uri",
            "https://hub.example/v1/auth/github/callback",
        ),
        ("state", state),
        ("code_challenge", CHALLENGE),
        ("code_challenge_method", "S256"),
    ] {
        let values: Vec<_> = pairs
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_ref())
            .collect();
        assert_eq!(values, vec![value], "parameter {key}");
    }
    assert_eq!(pairs.len(), 7);
    assert!(!url.as_str().contains(VERIFIER));
    assert!(!url.as_str().contains("secret"));
    Ok(())
}

#[tokio::test]
async fn given_valid_code_when_identifying_then_form_exchange_and_bearer_profile()
-> anyhow::Result<()> {
    let mut fixture =
        Fixture::start(vec![response("200 OK", TOKEN), response("200 OK", PROFILE)]).await?;
    let profile = fixture
        .provider()?
        .identify("code +&=%?#", VERIFIER)
        .await?;
    assert_eq!(profile.id, 42);
    assert_eq!(profile.login, "octocat");
    assert_eq!(profile.name, None);
    assert_eq!(profile.avatar_url, None);
    let token_request = fixture.request().await?;
    assert!(token_request.starts_with("POST /token HTTP/1.1\r\n"));
    assert_eq!(header(&token_request, "accept"), Some("application/json"));
    assert_eq!(
        header(&token_request, "content-type"),
        Some("application/x-www-form-urlencoded")
    );
    assert_eq!(header(&token_request, "authorization"), None);
    let (_, body) = token_request
        .split_once("\r\n\r\n")
        .ok_or_else(|| anyhow::anyhow!("missing form"))?;
    let pairs: Vec<_> = url::form_urlencoded::parse(body.as_bytes()).collect();
    for (key, value) in [
        ("grant_type", "authorization_code"),
        ("code", "code +&=%?#"),
        ("client_id", "client +&=%"),
        ("client_secret", "secret +&=%"),
        (
            "redirect_uri",
            "https://hub.example/v1/auth/github/callback",
        ),
        ("code_verifier", VERIFIER),
    ] {
        let values: Vec<_> = pairs
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_ref())
            .collect();
        assert_eq!(values, vec![value], "parameter {key}");
    }
    assert_eq!(pairs.len(), 6);
    let profile_request = fixture.request().await?;
    assert!(profile_request.starts_with("GET /profile HTTP/1.1\r\n"));
    assert_eq!(
        header(&profile_request, "authorization"),
        Some("Bearer synthetic-token")
    );
    assert_eq!(
        header(&profile_request, "accept"),
        Some("application/vnd.github+json")
    );
    Ok(())
}

#[tokio::test]
async fn given_mixed_case_bearer_and_extensions_when_identifying_then_accepts() -> anyhow::Result<()>
{
    let body =
        r#"{"access_token":"synthetic-token","token_type":"bEaReR","extension":{"new":true}}"#;
    let fixture =
        Fixture::start(vec![response("200 OK", body), response("200 OK", PROFILE)]).await?;
    assert_eq!(fixture.provider()?.identify("code", VERIFIER).await?.id, 42);
    Ok(())
}

#[tokio::test]
async fn given_invalid_token_response_when_identifying_then_fails_without_profile_or_secret_leaks()
-> anyhow::Result<()> {
    for (status, body) in [
        ("400 Bad Request", TOKEN),
        ("401 Unauthorized", TOKEN),
        ("500 Internal Server Error", TOKEN),
        ("200 OK", "not-json-secret-sentinel"),
        ("200 OK", "[]"),
        ("200 OK", r#"{"access_token":"synthetic-token"}"#),
        ("200 OK", r#"{"token_type":"Bearer"}"#),
        ("200 OK", r#"{"access_token":"","token_type":"Bearer"}"#),
        ("200 OK", r#"{"access_token":42,"token_type":"Bearer"}"#),
        (
            "200 OK",
            r#"{"access_token":"synthetic-token","token_type":"MAC"}"#,
        ),
        (
            "200 OK",
            r#"{"access_token":"synthetic-token","token_type":null}"#,
        ),
        (
            "200 OK",
            r#"{"access_token":"synthetic-token","token_type":"Bearer","error":"invalid_grant","error_description":"secret-sentinel"}"#,
        ),
        (
            "200 OK",
            r#"{"access_token":"bad\r\nheader","token_type":"Bearer"}"#,
        ),
    ] {
        let mut fixture =
            Fixture::start(vec![response(status, body), response("200 OK", PROFILE)]).await?;
        let result = fixture
            .provider()?
            .identify("code-sentinel", VERIFIER)
            .await;
        assert!(result.is_err(), "accepted {status}: {body}");
        if let Err(error) = result {
            assert_eq!(error.to_string(), "GitHub authentication failed");
            let diagnostic = format!("{error:?} {error}");
            for secret in [
                "secret-sentinel",
                "synthetic-token",
                "code-sentinel",
                VERIFIER,
                "secret +&=%",
            ] {
                assert!(!diagnostic.contains(secret));
            }
        }
        fixture.request().await?;
        assert!(
            fixture.requests.try_recv().is_err(),
            "profile fetched after token rejection"
        );
    }
    Ok(())
}

#[tokio::test]
async fn given_invalid_exchange_inputs_when_identifying_then_no_http_request() -> anyhow::Result<()>
{
    let oversized_code = "x".repeat(1025);
    for (code, verifier) in [
        ("", VERIFIER),
        (oversized_code.as_str(), VERIFIER),
        ("code", "short"),
        ("code", &"a".repeat(129)),
        ("code", &"é".repeat(43)),
        ("code", &format!("{}+", "a".repeat(42))),
    ] {
        let mut fixture =
            Fixture::start(vec![response("200 OK", TOKEN), response("200 OK", PROFILE)]).await?;
        assert!(fixture.provider()?.identify(code, verifier).await.is_err());
        assert!(fixture.requests.try_recv().is_err());
    }
    Ok(())
}

#[tokio::test]
async fn given_invalid_profile_when_identifying_then_rejects() -> anyhow::Result<()> {
    let long_login = format!(r#"{{"id":42,"login":"{}"}}"#, "a".repeat(101));
    for (status, body) in [
        ("403 Forbidden", PROFILE),
        ("200 OK", "not-json"),
        ("200 OK", r#"{"id":0,"login":"octocat"}"#),
        ("200 OK", r#"{"id":42,"login":""}"#),
        ("200 OK", r#"{"id":42}"#),
        ("200 OK", long_login.as_str()),
    ] {
        let fixture =
            Fixture::start(vec![response("200 OK", TOKEN), response(status, body)]).await?;
        assert!(
            fixture
                .provider()?
                .identify("code", VERIFIER)
                .await
                .is_err()
        );
    }
    Ok(())
}

#[tokio::test]
async fn given_oversized_token_or_profile_when_identifying_then_rejects() -> anyhow::Result<()> {
    let large_token = format!(
        r#"{{"access_token":"{}","token_type":"Bearer"}}"#,
        "a".repeat(8193)
    );
    let large_body = format!(
        r#"{{"access_token":"synthetic-token","token_type":"Bearer","padding":"{}"}}"#,
        "p".repeat(32768)
    );
    let chunked = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{large_body}\r\n0\r\n\r\n",
        large_body.len()
    );
    for token_response in [
        response("200 OK", &large_token),
        response("200 OK", &large_body),
        chunked,
    ] {
        let fixture = Fixture::start(vec![token_response, response("200 OK", PROFILE)]).await?;
        assert!(
            fixture
                .provider()?
                .identify("code", VERIFIER)
                .await
                .is_err()
        );
    }
    let large_profile = format!(
        r#"{{"id":42,"login":"octocat","padding":"{}"}}"#,
        "p".repeat(65536)
    );
    let fixture = Fixture::start(vec![
        response("200 OK", TOKEN),
        response("200 OK", &large_profile),
    ])
    .await?;
    assert!(
        fixture
            .provider()?
            .identify("code", VERIFIER)
            .await
            .is_err()
    );
    Ok(())
}
