use super::{
    BROWSER, HeaderMap, HubState, IntoResponse, Query, Redirect, Response, SESSION, State,
    StatusCode, allowed, cookie, drop_old_session, failure, set_cookie, store,
};
use serde::Deserialize;
use std::sync::Arc;

pub(super) async fn start(State(state): State<Arc<HubState>>, headers: HeaderMap) -> Response {
    let auth = &state.auth;
    let Some(provider) = &auth.provider else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "github_not_configured");
    };
    if !allowed(auth, &headers) {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    let csrf = store::token();
    let browser = store::token();
    let (challenge, verifier) = crate::auth::provider::new_pkce();
    if store::create_attempt(&auth.pool, &csrf, &browser, &verifier)
        .await
        .is_err()
    {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    }
    let mut response = Redirect::to(provider.authorize(&csrf, &challenge).as_str()).into_response();
    if set_cookie(&mut response, BROWSER, browser, store::LOGIN_TTL).is_err() {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    }
    response
}
#[derive(Deserialize)]
pub(super) struct Callback {
    code: Option<String>,
    state: Option<String>,
}
pub(super) async fn callback(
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
