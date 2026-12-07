//! Owner-selected profile; provider logins never select or overwrite a handle.
use super::{authorized, client_ip, failure, store};
use crate::web::HubState;
use axum::{
    Json,
    extract::{FromRequest, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    handle: String,
    display_name: String,
}

fn normalize_handle(value: &str) -> Option<String> {
    let handle = value.trim().to_ascii_lowercase();
    if !(3..=24).contains(&handle.len())
        || !handle.as_bytes()[0].is_ascii_lowercase()
        || !handle
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        || handle.starts_with("u_")
        || matches!(
            handle.as_str(),
            "admin"
                | "administrator"
                | "root"
                | "system"
                | "support"
                | "vnox"
                | "central"
                | "moderator"
                | "everyone"
                | "here"
        )
    {
        return None;
    }
    Some(handle)
}

fn normalize_name(value: &str) -> Option<&str> {
    // Reject controls before trimming, so line breaks cannot silently disappear.
    if value.chars().any(|c| c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
        return None;
    }
    let name = value.trim();
    (1..=64).contains(&name.chars().count()).then_some(name)
}

pub(super) async fn update(State(state): State<Arc<HubState>>, request: Request) -> Response {
    let user = match authorized(&state, request.headers()).await {
        Ok((user, _)) => user,
        Err(response) => return *response,
    };
    if !state
        .auth
        .allow_profile(&user.user_id, &client_ip(request.headers()))
    {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    // Extract only after authorization, including for oversized or invalid bodies.
    let body = match Json::<Profile>::from_request(request, &state).await {
        Ok(Json(body)) => body,
        Err(error) => {
            return failure(
                if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    StatusCode::PAYLOAD_TOO_LARGE
                } else {
                    StatusCode::BAD_REQUEST
                },
                "invalid_request",
            );
        }
    };
    let Some(handle) = normalize_handle(&body.handle) else {
        return failure(StatusCode::UNPROCESSABLE_ENTITY, "invalid_handle");
    };
    let Some(name) = normalize_name(&body.display_name) else {
        return failure(StatusCode::UNPROCESSABLE_ENTITY, "invalid_display_name");
    };
    // One statement serializes first selection, uniqueness and subsequent edits. Never
    // authorize a handle change using the potentially stale session snapshot above.
    let result = sqlx::query_as::<_, store::User>(
        "UPDATE accounts SET handle=?,display_name=?,profile_complete=1 \
         WHERE user_id=? AND (profile_complete=0 OR handle=?) \
         RETURNING user_id,handle,display_name,profile_complete,\
         COALESCE((SELECT '/v1/avatars/'||id FROM avatars WHERE user_id=accounts.user_id),'/v1/avatars/default-v2/'||accounts.user_id) AS avatar_url",
    )
    .bind(&handle).bind(name).bind(&user.user_id).bind(&handle)
    .fetch_optional(&state.auth.pool).await;
    match result {
        Ok(Some(user)) => Json(json!({"user":user})).into_response(),
        Ok(None) => failure(StatusCode::CONFLICT, "handle_locked"),
        Err(sqlx::Error::Database(error)) if error.is_unique_violation() => {
            failure(StatusCode::CONFLICT, "handle_taken")
        }
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    }
}
