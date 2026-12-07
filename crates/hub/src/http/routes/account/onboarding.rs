//! Profile-name decisions do not select or change the unique public handle.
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
struct Choice {
    decision: Decision,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Decision {
    Rename,
    Later,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Name {
    display_name: String,
}

pub(super) async fn decide(State(state): State<Arc<HubState>>, request: Request) -> Response {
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
    let Ok(Json(choice)) = Json::<Choice>::from_request(request, &state).await else {
        return failure(StatusCode::BAD_REQUEST, "invalid_request");
    };
    let decision = match choice.decision {
        Decision::Rename => "rename",
        Decision::Later => "later",
    };
    match sqlx::query("UPDATE account_onboarding SET decided_at=?,decision=? WHERE user_id=? AND decided_at IS NULL")
        .bind(store::now()).bind(decision).bind(&user.user_id).execute(&state.database).await {
        Ok(_) => Json(json!({"onboarding_pending":false})).into_response(),
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    }
}

pub(super) async fn rename(State(state): State<Arc<HubState>>, request: Request) -> Response {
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
    let Ok(Json(name)) = Json::<Name>::from_request(request, &state).await else {
        return failure(StatusCode::BAD_REQUEST, "invalid_request");
    };
    let Some(name) = normalize_name(&name.display_name) else {
        return failure(StatusCode::UNPROCESSABLE_ENTITY, "invalid_display_name");
    };
    // An explicit name save also resolves the first-registration prompt. Handle and
    // pending handle-selection semantics are independent and never touched here.
    let result: anyhow::Result<()> = async {
        let mut tx = state.database.begin().await?;
        sqlx::query("UPDATE accounts SET display_name=? WHERE user_id=?")
            .bind(name).bind(&user.user_id).execute(&mut *tx).await?;
        sqlx::query("UPDATE account_onboarding SET decided_at=?,decision='rename' WHERE user_id=? AND decided_at IS NULL")
            .bind(store::now()).bind(&user.user_id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }.await;
    match result {
        Ok(()) => Json(json!({"display_name":name,"onboarding_pending":false})).into_response(),
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    }
}
fn normalize_name(value: &str) -> Option<&str> {
    if value.chars().any(|c| c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) { return None; }
    let name = value.trim();
    (1..=64).contains(&name.chars().count()).then_some(name)
}
