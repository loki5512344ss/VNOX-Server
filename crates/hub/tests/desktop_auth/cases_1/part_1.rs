use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;
use vnox_hub::{
    auth::{self, store},
    database,
    identity::Issuer,
    web::{self, HubState},
};
async fn setup() -> anyhow::Result<(tempfile::TempDir, Arc<HubState>, Router, String, String)> {
    let dir = tempfile::tempdir()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
    }
    let issuer = Issuer::load_or_create(dir.path())?;
    let pool = database::open(dir.path(), &issuer).await?;
    let auth = auth::AuthService::with_provider(
        pool.clone(),
        url::Url::parse("https://central.loki-code.dev")?,
        None,
    );
    let user = store::upsert_email_identity(&pool, "test@example.org").await?;
    let (session, csrf) = store::create_session(&pool, &user.user_id).await?;
    let state = Arc::new(HubState {
        database: pool,
        auth: Arc::new(auth),
        issuer,
        smtp_configured: false,
        started: std::time::Instant::now(),
    });
    let app = web::router(state.clone());
    Ok((dir, state, app, session, csrf))
}
async fn call(
    app: &Router,
    path: &str,
    body: Value,
    session: Option<(&str, &str)>,
) -> anyhow::Result<(StatusCode, Value)> {
    let mut b = Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/json");
    if let Some((session, csrf)) = session {
        b = b
            .header("origin", "https://central.loki-code.dev")
            .header("cookie", format!("__Host-vnox_session={session}"))
            .header("x-csrf-token", csrf);
    }
    let response = app
        .clone()
        .oneshot(b.body(Body::from(body.to_string()))?)
        .await?;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 65536).await?;
    Ok((
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    ))
}
async fn start(app: &Router) -> anyhow::Result<(String, Value)> {
    let key = ed25519_dalek::SigningKey::generate(&mut rand::rng());
    let public = hex::encode(key.verifying_key().to_bytes());
    let (status, request) = call(
        app,
        "/v1/auth/desktop/start",
        json!({"public_key":public}),
        None,
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    Ok((public, request))
}
#[tokio::test]
async fn browser_approval_proof_binding_single_use_and_revocation() -> anyhow::Result<()> {
    let (_dir, state, app, session, csrf) = setup().await?;
    let (public, request) = start(&app).await?;
    let code = request["user_code"].as_str().unwrap();
    let secret = request["device_secret"].as_str().unwrap();
    assert!(
        !request["verification_uri"]
            .as_str()
            .unwrap()
            .contains(secret)
    );
    assert_eq!(
        call(
            &app,
            "/v1/auth/desktop/poll",
            json!({"device_secret":secret}),
            None
        )
        .await?
        .0,
        StatusCode::ACCEPTED
    );
    assert_eq!(
        call(&app, "/v1/auth/desktop/approve", json!({"code":code}), None)
            .await?
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &app,
            "/v1/auth/desktop/approve",
            json!({"code":code}),
            Some((&session, "wrong"))
        )
        .await?
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &app,
            "/v1/auth/desktop/approve",
            json!({"code":code}),
            Some((&session, &csrf))
        )
        .await?
        .0,
        StatusCode::OK
    );
    let (status, approved) = call(
        &app,
        "/v1/auth/desktop/poll",
        json!({"device_secret":secret}),
        None,
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let claims = hex::decode(approved["account_proof"]["claims"].as_str().unwrap()).unwrap();
    let claim: Value = serde_json::from_slice(&claims).unwrap();
    assert_eq!(claim["public_key"], public);
    assert_eq!(claim["subject"], approved["user"]["user_id"]);
    assert_eq!(
        claim["expires_at"].as_i64().unwrap() - claim["issued_at"].as_i64().unwrap(),
        600
    );
    let key = VerifyingKey::from_bytes(
        &hex::decode(&state.issuer.public_key)
            .unwrap()
            .try_into()
            .unwrap(),
    )
    .unwrap();
    let sig = Signature::from_slice(
        &hex::decode(approved["account_proof"]["signature"].as_str().unwrap()).unwrap(),
    )
    .unwrap();
    let mut transcript = b"VNOX-CENTRAL-ACCOUNT-v1\0".to_vec();
    transcript.extend_from_slice(&claims);
    key.verify_strict(&transcript, &sig).unwrap();
    assert_eq!(
        call(
            &app,
            "/v1/auth/desktop/poll",
            json!({"device_secret":secret}),
            None
        )
        .await?
        .0,
        StatusCode::GONE
    );
    let refresh = approved["refresh_secret"].as_str().unwrap();
    let body = json!({"refresh_secret":refresh});
    assert_eq!(
        call(&app, "/v1/auth/desktop/refresh", body.clone(), None)
            .await?
            .0,
        StatusCode::OK
    );
    let stored: String = sqlx::query_scalar("SELECT refresh_hash FROM desktop_devices")
        .fetch_one(&state.database)
        .await
        .unwrap();
    assert_eq!(stored, store::hash(refresh));
    assert_ne!(stored, refresh);
    assert_eq!(
        call(&app, "/v1/auth/desktop/revoke", body.clone(), None)
            .await?
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&app, "/v1/auth/desktop/refresh", body, None).await?.0,
        StatusCode::UNAUTHORIZED
    );
    Ok(())
}
#[tokio::test]
async fn canceled_expired_and_invalid_requests_fail_closed() -> anyhow::Result<()> {
    let (_dir, state, app, session, csrf) = setup().await?;
    for expire in [false, true] {
        let (_, request) = start(&app).await?;
        let secret = request["device_secret"].as_str().unwrap();
        let code = request["user_code"].as_str().unwrap();
        if expire {
            sqlx::query("UPDATE desktop_authorizations SET expires_at=0")
                .execute(&state.database)
                .await
                .unwrap();
        } else {
            assert_eq!(
                call(
                    &app,
                    "/v1/auth/desktop/cancel",
                    json!({"device_secret":secret}),
                    None
                )
                .await?
                .0,
                StatusCode::NO_CONTENT
            );
        }
        assert_eq!(
            call(
                &app,
                "/v1/auth/desktop/approve",
                json!({"code":code}),
                Some((&session, &csrf))
            )
            .await?
            .0,
            StatusCode::GONE
        );
        assert_eq!(
            call(
                &app,
                "/v1/auth/desktop/poll",
                json!({"device_secret":secret}),
                None
            )
            .await?
            .0,
            StatusCode::GONE
        );
    }
    assert_eq!(
        call(
            &app,
            "/v1/auth/desktop/start",
            json!({"public_key":"bad"}),
            None
        )
        .await?
        .0,
        StatusCode::BAD_REQUEST
    );
    Ok(())
}
