use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;
use vnox_hub::{
    auth::{self, store},
    database,
    identity::Issuer,
    web::{self, HubState},
};
const ORIGIN: &str = "https://central.loki-code.dev";
struct Fixture {
    _dir: tempfile::TempDir,
    state: Arc<HubState>,
    app: Router,
}
struct Session {
    user: store::User,
    token: String,
    csrf: String,
}
async fn fixture() -> anyhow::Result<Fixture> {
    let dir = tempfile::tempdir()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
    }
    let issuer = Issuer::load_or_create(dir.path())?;
    let pool = database::open(dir.path(), &issuer).await?;
    let auth = auth::AuthService::with_provider(pool.clone(), ORIGIN.parse()?, None);
    let state = Arc::new(HubState {
        database: pool,
        auth: Arc::new(auth),
        issuer,
        smtp_configured: false,
        started: std::time::Instant::now(),
    });
    Ok(Fixture {
        _dir: dir,
        app: web::router(state.clone()),
        state,
    })
}
impl Fixture {
    async fn login(&self, email: &str) -> anyhow::Result<Session> {
        let user = store::upsert_email_identity(&self.state.database, email).await?;
        let (token, csrf) = store::create_session(&self.state.database, &user.user_id).await?;
        Ok(Session { user, token, csrf })
    }
    fn request(&self, s: &Session, body: String) -> axum::http::Result<Request<Body>> {
        Request::builder()
            .method("PUT")
            .uri("/v1/account/profile")
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .header("cookie", format!("__Host-vnox_session={}", s.token))
            .header("x-csrf-token", &s.csrf)
            .body(Body::from(body))
    }
    async fn send(
        &self,
        r: axum::http::Result<Request<Body>>,
    ) -> anyhow::Result<(StatusCode, Value)> {
        let r = self.app.clone().oneshot(r?).await?;
        assert_eq!(r.headers()["cache-control"], "no-store");
        let status = r.status();
        Ok((
            status,
            serde_json::from_slice(&to_bytes(r.into_body(), 8192).await?)?,
        ))
    }
    async fn update(
        &self,
        s: &Session,
        handle: &str,
        name: &str,
    ) -> anyhow::Result<(StatusCode, Value)> {
        self.send(self.request(s, json!({"handle":handle,"display_name":name}).to_string()))
            .await
    }
}
#[tokio::test]
async fn selection_is_normalized_persisted_and_preserved_by_login() -> anyhow::Result<()> {
    let f = fixture().await?;
    let s = f.login("person@example.org").await?;
    assert!(!s.user.profile_complete);
    let (status, body) = f.update(&s, " Alice_123 ", " Алиса ").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user"]["handle"], "alice_123");
    assert_eq!(body["user"]["display_name"], "Алиса");
    assert_eq!(body["user"]["profile_complete"], true);
    assert_eq!(body["user"]["user_id"], s.user.user_id);
    let again = f.login("person@example.org").await?;
    assert_eq!(again.user.handle, "alice_123");
    assert_eq!(again.user.display_name, "Алиса");
    assert!(again.user.profile_complete);
    let session = f
        .send(
            Request::builder()
                .uri("/v1/auth/session")
                .header("cookie", format!("__Host-vnox_session={}", s.token))
                .body(Body::empty()),
        )
        .await?;
    assert_eq!(session.1["user"], body["user"]);
    assert_eq!(
        f.update(&s, "ALICE_123", "New name").await?.0,
        StatusCode::OK
    );
    assert_eq!(
        f.update(&again, "other_handle", "Changed").await?.1["error"],
        "handle_locked"
    );
    Ok(())
}
#[tokio::test]
async fn case_insensitive_claims_are_atomic_and_leave_loser_unchanged() -> anyhow::Result<()> {
    let f = fixture().await?;
    let a = f.login("a@example.org").await?;
    let b = f.login("b@example.org").await?;
    let (left, right) = tokio::join!(
        f.update(&a, "Same_Name", "A"),
        f.update(&b, "same_name", "B")
    );
    let (left, right) = (left?, right?);
    assert_eq!(
        [left.0, right.0]
            .iter()
            .filter(|s| **s == StatusCode::OK)
            .count(),
        1
    );
    let (loser, conflict) = if left.0 == StatusCode::OK {
        (&b, right)
    } else {
        (&a, left)
    };
    assert_eq!(conflict.0, StatusCode::CONFLICT);
    assert_eq!(conflict.1["error"], "handle_taken");
    let (user, _) = store::get_session(&f.state.database, &loser.token)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(user.handle, loser.user.handle);
    assert_eq!(user.display_name, loser.user.display_name);
    assert!(!user.profile_complete);
    Ok(())
}
#[tokio::test]
async fn concurrent_sessions_cannot_choose_two_handles() -> anyhow::Result<()> {
    let f = fixture().await?;
    let a = f.login("a@example.org").await?;
    let b = f.login("a@example.org").await?;
    let (left, right) = tokio::join!(
        f.update(&a, "first_name", "A"),
        f.update(&b, "second_name", "B")
    );
    let (left, right) = (left?, right?);
    assert_eq!(
        [left.0, right.0]
            .iter()
            .filter(|s| **s == StatusCode::OK)
            .count(),
        1
    );
    assert_eq!(
        if left.0 == StatusCode::OK {
            right.1
        } else {
            left.1
        }["error"],
        "handle_locked"
    );
    Ok(())
}
#[tokio::test]
async fn authorization_and_expiry_precede_body_parsing() -> anyhow::Result<()> {
    let f = fixture().await?;
    let s = f.login("a@example.org").await?;
    for (header, error) in [
        ("origin", "invalid_origin"),
        ("cookie", "not_authenticated"),
        ("x-csrf-token", "invalid_csrf"),
    ] {
        let mut r = f.request(&s, "invalid JSON".into())?;
        r.headers_mut().remove(header);
        assert_eq!(f.send(Ok(r)).await?.1["error"], error);
    }
    let mut r = f.request(&s, "x".repeat(2048))?;
    r.headers_mut()
        .insert("origin", "https://wrong.example".parse().unwrap());
    assert_eq!(f.send(Ok(r)).await?.1["error"], "invalid_origin");
    sqlx::query("UPDATE web_sessions SET expires_at=0")
        .execute(&f.state.database)
        .await
        .unwrap();
    assert_eq!(
        f.update(&s, "valid_name", "Name").await?.0,
        StatusCode::UNAUTHORIZED
    );
    Ok(())
}
#[tokio::test]
async fn validation_and_body_limits_leave_account_unchanged() -> anyhow::Result<()> {
    let f = fixture().await?;
    for handle in [
        "ab",
        "1alice",
        "алиса",
        "with-dash",
        "with space",
        "u_placeholder",
        "ADMIN",
        "root",
        "everyone",
        "abcdefghijklmnopqrstuvwxyz",
    ] {
        let s = f
            .login(&format!("{}@example.org", uuid::Uuid::new_v4()))
            .await?;
        assert_eq!(
            f.update(&s, handle, "Name").await?.1["error"],
            "invalid_handle"
        );
        assert!(
            !store::get_session(&f.state.database, &s.token)
                .await
                .unwrap()
                .unwrap()
                .0
                .profile_complete
        );
    }
    let s = f.login("names@example.org").await?;
    for name in [
        "".to_owned(),
        "   ".into(),
        "n\n".into(),
        "x\u{202e}y".into(),
        "x\u{2066}y".into(),
        "я".repeat(65),
    ] {
        assert_eq!(
            f.update(&s, "valid_name", &name).await?.1["error"],
            "invalid_display_name"
        );
    }
    for body in [
        "{}",
        "{",
        r#"{"handle":"valid_name","display_name":"Name","user_id":"other"}"#,
    ] {
        assert_eq!(
            f.send(f.request(&s, body.into())).await?.0,
            StatusCode::BAD_REQUEST
        );
    }
    let s = f.login("large@example.org").await?;
    assert_eq!(
        f.send(f.request(&s, "x".repeat(1025))).await?.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        f.update(&s, "valid_name", &"я".repeat(64)).await?.0,
        StatusCode::OK
    );
    Ok(())
}
