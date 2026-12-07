use super::{AuthService, email, store};
#[path = "login/email.rs"]
mod email_login;
#[path = "login/oauth.rs"]
mod oauth;
use crate::web::HubState;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post, put},
};
use cookie::{Cookie, SameSite};
use serde_json::json;
#[path = "media/avatar.rs"]
mod avatar;
mod desktop;
#[path = "media/desktop_avatar.rs"]
mod desktop_avatar;
#[path = "account/directory.rs"]
mod directory;
#[path = "account/onboarding.rs"]
mod onboarding;
#[path = "account/profile.rs"]
mod profile;
use std::sync::Arc;
use subtle::ConstantTimeEq;
const BROWSER: &str = "__Host-vnox_oauth";
const EMAIL_BROWSER: &str = "__Host-vnox_email";
const SESSION: &str = "__Host-vnox_session";
pub fn router() -> Router<Arc<HubState>> {
    Router::new()
        .route("/v1/auth/desktop/start", post(desktop::start))
        .route("/v1/auth/desktop/request", get(desktop::request))
        .route("/v1/auth/desktop/approve", post(desktop::approve))
        .route("/v1/auth/desktop/poll", post(desktop::poll))
        .route("/v1/auth/desktop/cancel", post(desktop::cancel))
        .route("/v1/auth/desktop/refresh", post(desktop::refresh))
        .route("/v1/auth/desktop/revoke", post(desktop::revoke))
        .layer(DefaultBodyLimit::max(4096))
        .route(
            "/v1/auth/desktop/profile",
            post(desktop_avatar::mutate).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/v1/auth/desktop/avatar",
            post(desktop_avatar::mutate)
                .delete(desktop_avatar::mutate)
                .layer(DefaultBodyLimit::max(crate::avatar::MAX_UPLOAD_BYTES)),
        )
        .route(
            "/v1/servers",
            get(directory::list)
                .post(directory::create)
                .layer(DefaultBodyLimit::max(4096)),
        )
        .route("/v1/servers/{id}", axum::routing::delete(directory::remove))
        .route("/v1/auth/github/start", get(oauth::start))
        .route("/v1/auth/github/callback", get(oauth::callback))
        .route(
            "/v1/auth/email/start",
            post(email_login::email_start).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/v1/auth/email/verify",
            post(email_login::email_verify).layer(DefaultBodyLimit::max(1024)),
        )
        .route("/v1/auth/session", get(session))
        .route("/v1/auth/logout", post(logout))
        .route(
            "/v1/account/avatar",
            post(avatar::upload).delete(avatar::remove),
        )
        .route(
            "/v1/account/onboarding",
            post(onboarding::decide).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/v1/account/display-name",
            post(onboarding::rename).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/v1/avatars/default-v2/{user_id}",
            get(avatar::generated_v2),
        )
        .route("/v1/avatars/{id}", get(avatar::serve))
        .route("/v1/avatars/default/{user_id}", get(avatar::generated))
        .route(
            "/v1/account/profile",
            put(profile::update).layer(DefaultBodyLimit::max(1024)),
        )
}
fn failure(status: StatusCode, code: &'static str) -> Response {
    (status, Json(json!({"error":code}))).into_response()
}
fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let mut found = None;
    let mut size = 0;
    for value in headers.get_all(header::COOKIE) {
        size += value.len();
        if size > 8192 {
            return None;
        }
        for part in value.to_str().ok()?.split(';') {
            let parsed = Cookie::parse(part.trim().to_owned()).ok()?;
            if parsed.name() == name {
                if found.is_some()
                    || parsed.value().len() != 64
                    || !parsed.value().bytes().all(|c| c.is_ascii_hexdigit())
                {
                    return None;
                }
                found = Some(parsed.value().to_owned());
            }
        }
    }
    found
}
fn set_cookie(
    response: &mut Response,
    name: &'static str,
    value: String,
    ttl: i64,
) -> anyhow::Result<()> {
    let value = Cookie::build((name, value))
        .secure(true)
        .http_only(true)
        .same_site(SameSite::Lax)
        .path("/")
        .max_age(cookie::time::Duration::seconds(ttl))
        .build()
        .to_string();
    response
        .headers_mut()
        .append(header::SET_COOKIE, value.parse()?);
    Ok(())
}
fn client_ip(headers: &HeaderMap) -> String {
    // The loopback-only service trusts only the reverse proxy, which overwrites this header.
    // IPv6 sources are grouped by /64 (one subscriber's usual allocation or smaller), and
    // IPv4-mapped addresses count as IPv4, so rotating host bits cannot dodge per-source limits.
    use std::net::IpAddr;
    match headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<IpAddr>().ok())
    {
        Some(IpAddr::V6(v6)) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let mut octets = v6.octets();
                octets[8..].fill(0);
                format!("{}/64", std::net::Ipv6Addr::from(octets))
            }
        },
        Some(v4) => v4.to_string(),
        None => "local".into(),
    }
}
fn allowed(auth: &AuthService, headers: &HeaderMap) -> bool {
    auth.allow(&client_ip(headers))
}
fn same_origin(auth: &AuthService, headers: &HeaderMap) -> bool {
    let origin = auth.origin.origin().ascii_serialization();
    headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) == Some(origin.as_str())
}
/// A fresh login replaces any session the browser already holds (no session fixation).
async fn drop_old_session(auth: &AuthService, headers: &HeaderMap) {
    if let Some(old) = cookie(headers, SESSION) {
        let _ = sqlx::query("DELETE FROM web_sessions WHERE token_hash=?")
            .bind(store::hash(&old))
            .execute(&auth.pool)
            .await;
    }
}

async fn session(State(state): State<Arc<HubState>>, headers: HeaderMap) -> Response {
    if let Some(token) = cookie(&headers, SESSION) {
        match store::get_session(&state.auth.pool, &token).await {
            Ok(Some((user, csrf))) => {
                let Ok(pending) = store::onboarding_pending(&state.auth.pool, &user.user_id).await
                else {
                    return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
                };
                return Json(json!({"authenticated":true,"user":user,"csrf_token":csrf,"onboarding_pending":pending}))
                    .into_response();
            }
            Err(_) => return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
            _ => {}
        }
    }
    Json(json!({"authenticated":false})).into_response()
}
/// Session gate for state-changing requests by a signed-in user: exact `Origin`, a live
/// session, and the session's CSRF token in `X-CSRF-Token`. Returns the user and session token.
async fn authorized(
    state: &HubState,
    headers: &HeaderMap,
) -> Result<(store::User, String), Box<Response>> {
    if !same_origin(&state.auth, headers) {
        return Err(Box::new(failure(StatusCode::FORBIDDEN, "invalid_origin")));
    }
    let Some(token) = cookie(headers, SESSION) else {
        return Err(Box::new(failure(
            StatusCode::UNAUTHORIZED,
            "not_authenticated",
        )));
    };
    let Ok(Some((user, csrf))) = store::get_session(&state.auth.pool, &token).await else {
        return Err(Box::new(failure(
            StatusCode::UNAUTHORIZED,
            "not_authenticated",
        )));
    };
    let supplied = headers
        .get("x-csrf-token")
        .map(|v| v.as_bytes())
        .unwrap_or_default();
    if !bool::from(csrf.as_bytes().ct_eq(supplied)) {
        return Err(Box::new(failure(StatusCode::FORBIDDEN, "invalid_csrf")));
    }
    Ok((user, token))
}
fn allowed_avatar(auth: &AuthService, user_id: &str, headers: &HeaderMap) -> bool {
    auth.allow_avatar(user_id, &client_ip(headers))
}
async fn logout(State(state): State<Arc<HubState>>, headers: HeaderMap) -> Response {
    let token = match authorized(&state, &headers).await {
        Ok((_, token)) => token,
        Err(response) => return *response,
    };
    if sqlx::query("DELETE FROM web_sessions WHERE token_hash=?")
        .bind(store::hash(&token))
        .execute(&state.auth.pool)
        .await
        .is_err()
    {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    if set_cookie(&mut response, SESSION, String::new(), 0).is_err() {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    }
    response
}
