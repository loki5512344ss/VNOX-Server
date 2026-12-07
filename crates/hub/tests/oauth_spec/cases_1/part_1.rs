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
