//! Independent RFC6749/7636 cases; expectations come from the OAuth contract.

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tower::ServiceExt;
use vnox_hub::{
    auth::{
        AuthService,
        provider::{GitHubProfile, ProviderError},
    },
    database,
    identity::Issuer,
    web,
};

struct CallbackProvider(Arc<AtomicUsize>, Url);

#[tokio::test]
async fn given_started_authorization_when_stored_then_hashed_pair_and_ten_minute_ttl()
-> anyhow::Result<()> {
    let fixture = CallbackFixture::new().await?;
    let before = vnox_hub::auth::store::now();
    let (state, cookie) = fixture.start().await?;
    let after = vnox_hub::auth::store::now();
    let browser = cookie
        .split_once('=')
        .ok_or_else(|| anyhow::anyhow!("missing browser value"))?
        .1;
    let (state_hash, browser_hash, expires_at): (String, String, i64) =
        sqlx::query_as("SELECT state_hash, browser_hash, expires_at FROM oauth_attempts")
            .fetch_one(&fixture.pool)
            .await?;
    assert_eq!(state_hash, vnox_hub::auth::store::hash(&state));
    assert_eq!(browser_hash, vnox_hub::auth::store::hash(browser));
    assert_ne!(state_hash, state);
    assert_ne!(browser_hash, browser);
    assert!((before + 600..=after + 600).contains(&expires_at));
    Ok(())
}

impl IdentityProvider for CallbackProvider {
    fn authorize(&self, state: &str, challenge: &str) -> Url {
        let mut url = self.1.clone();
        url.query_pairs_mut()
            .append_pair("state", state)
            .append_pair("code_challenge", challenge);
        url
    }

    fn identify<'a>(
        &'a self,
        _code: &'a str,
        _verifier: &'a str,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<GitHubProfile, ProviderError>> + Send + 'a>,
    > {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Err(ProviderError) })
    }
}

struct CallbackFixture {
    router: axum::Router,
    pool: sqlx::SqlitePool,
    calls: Arc<AtomicUsize>,
    _dir: tempfile::TempDir,
}

impl CallbackFixture {
    async fn new() -> anyhow::Result<Self> {
        let dir = tempfile::tempdir()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
        }
        let issuer = Issuer::load_or_create(dir.path())?;
        let pool = database::open(dir.path(), &issuer).await?;
        let calls = Arc::new(AtomicUsize::new(0));
        let auth = AuthService::with_provider(
            pool.clone(),
            Url::parse("https://central.loki-code.dev")?,
            Some(Arc::new(CallbackProvider(
                Arc::clone(&calls),
                Url::parse("https://provider.example/authorize")?,
            ))),
        );
        let state = Arc::new(web::HubState {
            database: pool.clone(),
            auth: Arc::new(auth),
            issuer,
            smtp_configured: false,
            started: std::time::Instant::now(),
        });
        Ok(Self {
            router: web::router(state),
            pool,
            calls,
            _dir: dir,
        })
    }

    async fn start(&self) -> anyhow::Result<(String, String)> {
        let response = self
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/auth/github/start")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let location = Url::parse(
            response
                .headers()
                .get("location")
                .ok_or_else(|| anyhow::anyhow!("missing location"))?
                .to_str()?,
        )?;
        let state = location
            .query_pairs()
            .find(|(key, _)| key == "state")
            .ok_or_else(|| anyhow::anyhow!("missing state"))?
            .1
            .into_owned();
        let cookie = response
            .headers()
            .get("set-cookie")
            .ok_or_else(|| anyhow::anyhow!("missing browser cookie"))?
            .to_str()?
            .split(';')
            .next()
            .ok_or_else(|| anyhow::anyhow!("empty cookie"))?
            .to_owned();
        Ok((state, cookie))
    }

    async fn callback(
        &self,
        params: &[(&str, &str)],
        cookie: Option<&str>,
    ) -> anyhow::Result<StatusCode> {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(params.iter().copied())
            .finish();
        let mut request = Request::builder().uri(format!("/v1/auth/github/callback?{query}"));
        if let Some(cookie) = cookie {
            request = request.header("cookie", cookie);
        }
        Ok(self
            .router
            .clone()
            .oneshot(request.body(Body::empty())?)
            .await?
            .status())
    }
}

#[tokio::test]
async fn given_invalid_callback_fields_when_called_then_provider_is_not_invoked()
-> anyhow::Result<()> {
    let fixture = CallbackFixture::new().await?;
    let (state, cookie) = fixture.start().await?;
    let long_code = "c".repeat(1025);
    let long_state = "s".repeat(257);
    for params in [
        vec![("state", state.as_str())],
        vec![("code", "code")],
        vec![("code", ""), ("state", state.as_str())],
        vec![("code", long_code.as_str()), ("state", state.as_str())],
        vec![("code", "code"), ("state", long_state.as_str())],
        vec![("code", "code"), ("state", "unknown-state")],
    ] {
        assert!(!fixture.callback(&params, Some(&cookie)).await?.is_success());
        assert_eq!(fixture.calls.load(Ordering::SeqCst), 0);
    }
    Ok(())
}

#[tokio::test]
async fn given_wrong_or_missing_browser_when_callback_then_provider_is_not_invoked()
-> anyhow::Result<()> {
    let fixture = CallbackFixture::new().await?;
    let (state, cookie) = fixture.start().await?;
    let (_, other_cookie) = fixture.start().await?;
    for browser in [None, Some(other_cookie.as_str())] {
        fixture
            .callback(&[("code", "code"), ("state", &state)], browser)
            .await?;
        assert_eq!(fixture.calls.load(Ordering::SeqCst), 0);
    }
    fixture
        .callback(&[("code", "code"), ("state", &state)], Some(&cookie))
        .await?;
    assert_eq!(
        fixture.calls.load(Ordering::SeqCst),
        1,
        "mismatched browser must not consume the valid pair"
    );
    Ok(())
}

#[tokio::test]
async fn given_consumed_state_when_provider_fails_then_replay_is_rejected() -> anyhow::Result<()> {
    let fixture = CallbackFixture::new().await?;
    let (state, cookie) = fixture.start().await?;
    let params = [("code", "code"), ("state", state.as_str())];
    fixture.callback(&params, Some(&cookie)).await?;
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
    fixture.callback(&params, Some(&cookie)).await?;
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[tokio::test]
async fn given_concurrent_callbacks_when_same_pair_then_exactly_one_identify() -> anyhow::Result<()>
{
    let fixture = CallbackFixture::new().await?;
    let (state, cookie) = fixture.start().await?;
    let params = [("code", "code"), ("state", state.as_str())];
    let (first, second) = tokio::join!(
        fixture.callback(&params, Some(&cookie)),
        fixture.callback(&params, Some(&cookie))
    );
    first?;
    second?;
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[tokio::test]
async fn given_expired_state_when_callback_then_no_identify() -> anyhow::Result<()> {
    let fixture = CallbackFixture::new().await?;
    let (state, cookie) = fixture.start().await?;
    let rows = sqlx::query("UPDATE oauth_attempts SET expires_at = ? WHERE state_hash = ?")
        .bind(vnox_hub::auth::store::now() - 1)
        .bind(vnox_hub::auth::store::hash(&state))
        .execute(&fixture.pool)
        .await?;
    assert_eq!(rows.rows_affected(), 1);
    fixture
        .callback(&[("code", "code"), ("state", &state)], Some(&cookie))
        .await?;
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 0);
    Ok(())
}

use std::{collections::HashSet, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::mpsc,
    task::JoinHandle,
};
use url::Url;
use vnox_hub::auth::{
    GitHubConfig,
    provider::{GitHubProvider, IdentityProvider, new_pkce, pkce_challenge},
};

const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const TOKEN: &str = r#"{"access_token":"synthetic-token","token_type":"Bearer"}"#;
const PROFILE: &str = r#"{"id":42,"login":"octocat","name":null,"avatar_url":null}"#;

#[tokio::test]
async fn given_stalled_token_body_when_identifying_then_request_deadline_applies()
-> anyhow::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = Url::parse(&format!("http://{}/", listener.local_addr()?))?;
    let (sender, requests) = mpsc::unbounded_channel();
    let task = tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        let mut bytes = [0; 4096];
        if stream.read(&mut bytes).await.is_err() {
            return;
        }
        let _ = sender.send("token request received".to_owned());
        if stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n{").await.is_err() { return; }
        tokio::time::sleep(Duration::from_secs(30)).await;
    });
    let mut fixture = Fixture {
        base,
        requests,
        task,
    };
    let provider = fixture.provider()?;
    let result =
        tokio::time::timeout(Duration::from_secs(18), provider.identify("code", VERIFIER)).await?;
    assert!(result.is_err(), "stalled token body was accepted");
    fixture.request().await?;
    Ok(())
}

#[tokio::test]
async fn given_exact_size_limits_when_identifying_then_boundary_values_are_accepted()
-> anyhow::Result<()> {
    let token = "A".repeat(8192);
    let mut token_body =
        serde_json::json!({"access_token": token, "token_type": "Bearer"}).to_string();
    token_body.push_str(&" ".repeat(32768 - token_body.len()));
    let mut profile_body = PROFILE.to_owned();
    profile_body.push_str(&" ".repeat(65536 - profile_body.len()));
    let mut fixture = Fixture::start(vec![
        response("200 OK", &token_body),
        response("200 OK", &profile_body),
    ])
    .await?;
    assert_eq!(
        fixture
            .provider()?
            .identify(&"c".repeat(1024), &format!("{}._~-", "a".repeat(124)))
            .await?
            .id,
        42
    );
    fixture.request().await?;
    let request = fixture.request().await?;
    assert_eq!(
        header(&request, "authorization"),
        Some(format!("Bearer {token}").as_str())
    );
    Ok(())
}

#[tokio::test]
async fn given_invalid_bearer_grammar_when_identifying_then_no_profile() -> anyhow::Result<()> {
    for token in [
        " leading",
        "trailing ",
        "inner space",
        "a\tb",
        "a\nb",
        "a\rb",
        "a\u{7f}b",
        "a\u{1}b",
        "a=b",
        "=abc",
        "a=b=",
        "é",
        "a:b",
    ] {
        let body = serde_json::json!({"access_token": token, "token_type": "Bearer"}).to_string();
        let mut fixture =
            Fixture::start(vec![response("200 OK", &body), response("200 OK", PROFILE)]).await?;
        assert!(
            fixture
                .provider()?
                .identify("code", VERIFIER)
                .await
                .is_err(),
            "accepted invalid bearer {token:?}"
        );
        fixture.request().await?;
        assert!(
            fixture.requests.try_recv().is_err(),
            "profile fetched after invalid bearer"
        );
    }
    Ok(())
}

#[tokio::test]
async fn given_valid_bearer_grammar_when_identifying_then_header_preserves_token()
-> anyhow::Result<()> {
    for token in ["AZaz09-._~+/", "AZaz09-._~+/=", "AZaz09-._~+/=="] {
        let body = serde_json::json!({"access_token": token, "token_type": "Bearer"}).to_string();
        let mut fixture =
            Fixture::start(vec![response("200 OK", &body), response("200 OK", PROFILE)]).await?;
        assert_eq!(fixture.provider()?.identify("code", VERIFIER).await?.id, 42);
        fixture.request().await?;
        let request = fixture.request().await?;
        assert_eq!(
            header(&request, "authorization"),
            Some(format!("Bearer {token}").as_str())
        );
    }
    Ok(())
}

struct Fixture {
    base: Url,
    requests: mpsc::UnboundedReceiver<String>,
    task: JoinHandle<()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Fixture {
    async fn start(responses: Vec<String>) -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let base = Url::parse(&format!("http://{}/", listener.local_addr()?))?;
        let (sender, requests) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let Ok(count) = stream.read(&mut buffer).await else {
                        return;
                    };
                    if count == 0 {
                        return;
                    }
                    request.extend_from_slice(&buffer[..count]);
                    if request.len() > 32768 {
                        return;
                    }
                    let text = String::from_utf8_lossy(&request);
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .lines()
                            .find_map(|line| {
                                let (key, value) = line.split_once(':')?;
                                key.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break;
                        }
                    }
                }
                if sender
                    .send(String::from_utf8_lossy(&request).into_owned())
                    .is_err()
                {
                    return;
                }
                if stream.write_all(response.as_bytes()).await.is_err() {
                    return;
                }
            }
        });
        Ok(Self {
            base,
            requests,
            task,
        })
    }

    fn provider(&self) -> anyhow::Result<GitHubProvider> {
        #[allow(
            deprecated,
            reason = "test transport uses the configured ring TLS backend"
        )]
        let _ = rustls::crypto::ring::default_provider().install_default();
        GitHubProvider::with_transport(
            &GitHubConfig {
                client_id: "client +&=%".into(),
                client_secret: "secret +&=%".into(),
            },
            &Url::parse("https://hub.example/some/path?ignored=yes")?,
            reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            self.base.join("authorize?existing=kept")?,
            self.base.join("token")?,
            self.base.join("profile")?,
        )
    }

    async fn request(&mut self) -> anyhow::Result<String> {
        tokio::time::timeout(Duration::from_secs(2), self.requests.recv())
            .await?
            .ok_or_else(|| anyhow::anyhow!("fixture received no request"))
    }
}

fn response(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn header<'a>(request: &'a str, name: &str) -> Option<&'a str> {
    request.split("\r\n\r\n").next()?.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

#[test]
fn given_appendix_b_verifier_when_hashed_then_exact_s256_challenge() {
    assert_eq!(pkce_challenge(VERIFIER), CHALLENGE);
}

#[test]
fn given_new_authorizations_when_generating_pkce_then_url_safe_unique_pairs() {
    let mut verifiers = HashSet::new();
    let mut challenges = HashSet::new();
    for _ in 0..64 {
        let (challenge, verifier) = new_pkce();
        for value in [&challenge, &verifier] {
            assert_eq!(value.len(), 43);
            assert!(
                value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            );
        }
        assert!(verifiers.insert(verifier));
        assert!(challenges.insert(challenge));
    }
}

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
