use super::{AuthService, email, store};
use crate::{
    mail::{layout::Lang, templates},
    web::HubState,
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Query, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post, put},
};
use cookie::{Cookie, SameSite};
use oauth2::{CsrfToken, PkceCodeChallenge};
use serde::Deserialize;
use serde_json::json;
mod avatar;
mod desktop;
mod desktop_avatar;
mod directory;
mod onboarding;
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
        .route("/v1/auth/github/start", get(start))
        .route("/v1/auth/github/callback", get(callback))
        .route(
            "/v1/auth/email/start",
            post(email_start).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/v1/auth/email/verify",
            post(email_verify).layer(DefaultBodyLimit::max(1024)),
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
async fn start(State(state): State<Arc<HubState>>, headers: HeaderMap) -> Response {
    let auth = &state.auth;
    let Some(provider) = &auth.provider else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "github_not_configured");
    };
    if !allowed(auth, &headers) {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    let csrf = CsrfToken::new_random();
    let browser = store::token();
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    if store::create_attempt(&auth.pool, csrf.secret(), &browser, verifier.secret())
        .await
        .is_err()
    {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    }
    let mut response = Redirect::to(provider.authorize(csrf, challenge).as_str()).into_response();
    if set_cookie(&mut response, BROWSER, browser, store::LOGIN_TTL).is_err() {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    }
    response
}
#[derive(Deserialize)]
struct Callback {
    code: Option<String>,
    state: Option<String>,
}
async fn callback(
    State(state): State<Arc<HubState>>,
    headers: HeaderMap,
    Query(query): Query<Callback>,
) -> Response {
    let auth = &state.auth;
    let Some(provider) = &auth.provider else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "github_not_configured");
    };
    if !allowed(auth, &headers) {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    let (Some(code), Some(csrf), Some(browser)) =
        (query.code, query.state, cookie(&headers, BROWSER))
    else {
        return failure(StatusCode::BAD_REQUEST, "invalid_login");
    };
    if code.is_empty() || code.len() > 1024 || csrf.len() > 256 {
        return failure(StatusCode::BAD_REQUEST, "invalid_login");
    }
    let Ok(Some(verifier)) = store::consume_attempt(&auth.pool, &csrf, &browser).await else {
        return failure(StatusCode::BAD_REQUEST, "invalid_login");
    };
    let Ok(profile) = provider.identify(&code, &verifier).await else {
        return failure(StatusCode::BAD_GATEWAY, "github_login_failed");
    };
    let Ok(user) = store::upsert_identity(&auth.pool, &profile).await else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    };
    let Ok((token, _)) = store::create_session(&auth.pool, &user.user_id).await else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    };
    drop_old_session(auth, &headers).await;
    let Ok(account_url) = auth.origin.join("account") else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    };
    let mut response = Redirect::to(account_url.as_str()).into_response();
    if set_cookie(&mut response, SESSION, token, store::SESSION_TTL).is_err()
        || set_cookie(&mut response, BROWSER, String::new(), 0).is_err()
    {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    }
    response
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmailStart {
    email: String,
    lang: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmailVerify {
    email: String,
    code: String,
}

/// Unauthenticated, state-changing POSTs have no session CSRF token to check. Instead:
/// the exact `Origin` is required (browsers always send it on cross-origin POSTs), the body
/// must be JSON (a non-simple request that cannot be forged by a plain form), and the code
/// is bound to a random `__Host-` cookie created by `start`, so a code can only be redeemed
/// by the browser that asked for it. A forged cross-site request can therefore neither
/// plant an attacker's login in a victim's browser nor redeem a victim's code.
async fn email_start(
    State(state): State<Arc<HubState>>,
    headers: HeaderMap,
    body: Result<Json<EmailStart>, JsonRejection>,
) -> Response {
    let auth = &state.auth;
    let Some(mail) = &auth.email else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "email_not_configured");
    };
    if !same_origin(auth, &headers) {
        return failure(StatusCode::FORBIDDEN, "invalid_origin");
    }
    let Ok(Json(body)) = body else {
        return failure(StatusCode::BAD_REQUEST, "invalid_request");
    };
    if !allowed(auth, &headers) {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    let Some(address) = email::normalize_email(&body.email) else {
        return failure(StatusCode::BAD_REQUEST, "invalid_email");
    };
    let lang = Lang::from_tag(body.lang.as_deref());
    let source = mail.source_mac(&client_ip(&headers));
    let previous = cookie(&headers, EMAIL_BROWSER);
    let chain = match mail
        .reserve_send(
            &auth.pool,
            &mail.email_mac(&address),
            &source,
            previous.as_deref(),
        )
        .await
    {
        Ok(email::Reservation::Allowed { chain }) => chain,
        Ok(email::Reservation::Denied) => {
            return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
        }
        Err(_) => return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    };
    // Housekeeping failures must not block sign-in; expiry is enforced on every read.
    let _ = store::cleanup(&auth.pool).await;
    let browser = store::token();
    let Ok((attempt_id, code)) = mail
        .create_attempt(&auth.pool, &address, &browser, previous.as_deref(), chain)
        .await
    else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    };
    let message = match templates::render_email_code(&auth.origin, &code, lang) {
        Ok(message) => message,
        Err(_) => {
            mail.discard_attempt(&auth.pool, &attempt_id).await;
            return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
        }
    };
    // Whether the address already has an account is never consulted here, so the response,
    // its timing and its cookie are identical for known and unknown addresses.
    let delivery = tokio::time::timeout(
        std::time::Duration::from_secs(25),
        mail.sender.send(&address, message),
    )
    .await;
    if !matches!(delivery, Ok(Ok(()))) {
        mail.discard_attempt(&auth.pool, &attempt_id).await;
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    }
    let mut response = (
        StatusCode::ACCEPTED,
        Json(json!({
            "status": "code_requested",
            "expires_in": email::CODE_TTL,
            "resend_after": mail.limits.address_cooldown
        })),
    )
        .into_response();
    if set_cookie(&mut response, EMAIL_BROWSER, browser, email::CODE_TTL).is_err() {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    }
    response
}

async fn email_verify(
    State(state): State<Arc<HubState>>,
    headers: HeaderMap,
    body: Result<Json<EmailVerify>, JsonRejection>,
) -> Response {
    let auth = &state.auth;
    let Some(mail) = &auth.email else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "email_not_configured");
    };
    if !same_origin(auth, &headers) {
        return failure(StatusCode::FORBIDDEN, "invalid_origin");
    }
    let Ok(Json(body)) = body else {
        return failure(StatusCode::BAD_REQUEST, "invalid_request");
    };
    if !allowed(auth, &headers) {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    let (Some(browser), Some(address)) = (
        cookie(&headers, EMAIL_BROWSER),
        email::normalize_email(&body.email),
    ) else {
        return failure(StatusCode::BAD_REQUEST, "invalid_code");
    };
    if !email::valid_code_shape(&body.code) {
        return failure(StatusCode::BAD_REQUEST, "invalid_code");
    }
    match mail
        .verify(&auth.pool, &address, &body.code, &browser)
        .await
    {
        Ok(true) => {}
        Ok(false) => return failure(StatusCode::BAD_REQUEST, "invalid_code"),
        Err(_) => return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    }
    let Ok(user) = store::upsert_email_identity(&auth.pool, &address).await else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    };
    let Ok((token, csrf)) = store::create_session(&auth.pool, &user.user_id).await else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    };
    drop_old_session(auth, &headers).await;
    let Ok(pending) = store::onboarding_pending(&auth.pool, &user.user_id).await else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    };
    let mut response = Json(
        json!({"authenticated":true,"user":user,"csrf_token":csrf,"onboarding_pending":pending}),
    )
    .into_response();
    if set_cookie(&mut response, SESSION, token, store::SESSION_TTL).is_err()
        || set_cookie(&mut response, EMAIL_BROWSER, String::new(), 0).is_err()
    {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    }
    response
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
