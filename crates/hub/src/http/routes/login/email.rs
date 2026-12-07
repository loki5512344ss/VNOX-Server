use super::{
    EMAIL_BROWSER, HeaderMap, HubState, IntoResponse, Json, Response, SESSION, State, StatusCode,
    allowed, client_ip, cookie, drop_old_session, email, failure, same_origin, set_cookie, store,
};
use crate::mail::{layout::Lang, templates};
use axum::extract::rejection::JsonRejection;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EmailStart {
    email: String,
    lang: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EmailVerify {
    email: String,
    code: String,
}

/// Unauthenticated, state-changing POSTs have no session CSRF token to check. Instead:
/// the exact `Origin` is required (browsers always send it on cross-origin POSTs), the body
/// must be JSON (a non-simple request that cannot be forged by a plain form), and the code
/// is bound to a random `__Host-` cookie created by `start`, so a code can only be redeemed
/// by the browser that asked for it. A forged cross-site request can therefore neither
/// plant an attacker's login in a victim's browser nor redeem a victim's code.
pub(super) async fn email_start(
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

pub(super) async fn email_verify(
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
