use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, Response, StatusCode},
};
use serde_json::{Value, json};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};
use tower::ServiceExt;
use vnox_hub::{
    auth::{
        self,
        email::{CodeSender, EmailAuth, EmailLimits},
        provider::GitHubProfile,
        store,
    },
    database,
    identity::Issuer,
    mail::templates::Email,
    web::{self, HubState},
};

const ORIGIN: &str = "https://central.loki-code.dev";

#[derive(Default)]
struct Recorder {
    sent: Mutex<Vec<(String, Email)>>,
    fail: bool,
}
impl CodeSender for Recorder {
    fn send<'a>(
        &'a self,
        recipient: &'a str,
        email: Email,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>> {
        Box::pin(async move {
            if self.fail {
                anyhow::bail!("simulated outage");
            }
            self.sent
                .lock()
                .map_err(|error| anyhow::anyhow!("email recorder lock poisoned: {error}"))?
                .push((recipient.to_owned(), email));
            Ok(())
        })
    }
}
impl Recorder {
    fn last_code(&self) -> anyhow::Result<String> {
        let sent = self
            .sent
            .lock()
            .map_err(|error| anyhow::anyhow!("email recorder lock poisoned: {error}"))?;
        let Some((_, email)) = sent.last() else {
            anyhow::bail!("no email message was recorded");
        };
        let text = &email.text;
        let digits: Vec<&str> = text
            .split(|c: char| !c.is_ascii_digit())
            .filter(|part| part.len() == 8)
            .collect();
        assert_eq!(digits.len(), 1, "exactly one code in the message");
        Ok(digits[0].to_owned())
    }
    fn count(&self) -> anyhow::Result<usize> {
        Ok(self
            .sent
            .lock()
            .map_err(|error| anyhow::anyhow!("email recorder lock poisoned: {error}"))?
            .len())
    }
}

struct Harness {
    _dir: tempfile::TempDir,
    state: Arc<HubState>,
    app: Router,
    mail: Arc<Recorder>,
}

async fn harness_with(limits: EmailLimits, fail: bool, enabled: bool) -> anyhow::Result<Harness> {
    let dir = tempfile::tempdir()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
    }
    let issuer = Issuer::load_or_create(dir.path())?;
    let pool = database::open(dir.path(), &issuer).await?;
    let mail = Arc::new(Recorder {
        fail,
        ..Default::default()
    });
    let mut auth = auth::AuthService::with_provider(pool.clone(), url::Url::parse(ORIGIN)?, None);
    if enabled {
        let mut email = EmailAuth::new([42; 32], mail.clone());
        email.limits = limits;
        auth = auth.with_email(email);
    }
    let state = Arc::new(HubState {
        database: pool,
        auth: Arc::new(auth),
        issuer,
        smtp_configured: enabled,
        started: std::time::Instant::now(),
    });
    Ok(Harness {
        _dir: dir,
        app: web::router(state.clone()),
        state,
        mail,
    })
}

fn relaxed() -> EmailLimits {
    EmailLimits {
        address_cooldown: 0,
        per_address_hour: 1000,
        per_source_hour: 1000,
        global_hour: 1000,
        global_resend_reserve: 0,
    }
}

async fn harness() -> anyhow::Result<Harness> {
    harness_with(relaxed(), false, true).await
}

struct Post<'a> {
    path: &'a str,
    body: Value,
    cookie: Option<&'a str>,
    origin: Option<&'a str>,
    ip: &'a str,
}
fn post<'a>(path: &'a str, body: Value) -> Post<'a> {
    Post {
        path,
        body,
        cookie: None,
        origin: Some(ORIGIN),
        ip: "198.51.100.7",
    }
}
impl Post<'_> {
    fn request(&self) -> axum::http::Result<Request<Body>> {
        let mut builder = Request::builder()
            .method("POST")
            .uri(self.path)
            .header("content-type", "application/json")
            .header("x-forwarded-for", self.ip);
        if let Some(origin) = self.origin {
            builder = builder.header("origin", origin);
        }
        if let Some(cookie) = self.cookie {
            builder = builder.header("cookie", cookie);
        }
        builder.body(Body::from(self.body.to_string()))
    }
}

async fn send(
    app: &Router,
    request: axum::http::Result<Request<Body>>,
) -> anyhow::Result<(StatusCode, Vec<String>, String)> {
    let response: Response<Body> = app.clone().oneshot(request?).await?;
    let status = response.status();
    let cookies = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().map(str::to_owned))
        .collect::<Result<Vec<_>, _>>()?;
    let body = String::from_utf8(to_bytes(response.into_body(), 65536).await?.to_vec())?;
    Ok((status, cookies, body))
}

fn pair(cookies: &[String], name: &str) -> anyhow::Result<String> {
    let cookie = cookies
        .iter()
        .find(|c| c.starts_with(&format!("{name}=")))
        .ok_or_else(|| anyhow::anyhow!("{name} cookie missing"))?
        .split(';')
        .next()
        .ok_or_else(|| anyhow::anyhow!("{name} cookie has no value"))?;
    Ok(cookie.to_owned())
}

/// Requests a code; returns the browser-binding cookie pair.
async fn start(h: &Harness, email: &str) -> anyhow::Result<String> {
    let (status, cookies, _) = send(
        &h.app,
        post("/v1/auth/email/start", json!({"email": email})).request(),
    )
    .await?;
    assert_eq!(status, StatusCode::ACCEPTED);
    pair(&cookies, "__Host-vnox_email")
}

async fn verify(
    h: &Harness,
    cookie: Option<&str>,
    email: &str,
    code: &str,
) -> anyhow::Result<(StatusCode, Vec<String>, String)> {
    let mut request = post(
        "/v1/auth/email/verify",
        json!({"email": email, "code": code}),
    );
    request.cookie = cookie;
    send(&h.app, request.request()).await
}
