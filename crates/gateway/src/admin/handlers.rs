//! Handlers for the embedded Central admin routes (routing and auth live in `super`).

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;

use super::{
    AUDIT_ACTOR, AUDIT_GUILD, CentralAdminState, DEFAULT_INVITE_TTL, MAX_INVITE_TTL, json_response,
    now_secs,
};

pub(super) async fn get_issuer(State(state): State<CentralAdminState>) -> Response {
    json_response(
        StatusCode::OK,
        serde_json::json!({
            "issuer": state.issuer.id.to_string(),
            "public_key": state.issuer.public_key,
        }),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateInviteBody {
    handle: Option<String>,
    ttl: Option<i64>,
}

fn valid_handle(handle: &str) -> bool {
    (1..=32).contains(&handle.len())
        && handle
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

pub(super) async fn create_invite(
    State(state): State<CentralAdminState>,
    body: Result<Json<CreateInviteBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Json(req) = match body {
        Ok(v) => v,
        // Preserves the rejection status (400 malformed JSON, 413 over the body limit).
        Err(e) => return e.into_response(),
    };
    if let Some(handle) = &req.handle
        && !valid_handle(handle)
    {
        return json_response(
            StatusCode::BAD_REQUEST,
            serde_json::json!({"error": "invalid handle"}),
        );
    }
    let ttl = req.ttl.unwrap_or(DEFAULT_INVITE_TTL);
    if !(1..=MAX_INVITE_TTL).contains(&ttl) {
        return json_response(
            StatusCode::BAD_REQUEST,
            serde_json::json!({"error": "ttl out of range"}),
        );
    }
    let now = now_secs();
    let invite = match state
        .storage
        .create_central_invite(req.handle.clone(), ttl, now)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            return json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                serde_json::json!({"error": e.to_string()}),
            );
        }
    };
    let _ = state
        .storage
        .append_audit_log(
            AUDIT_GUILD,
            AUDIT_ACTOR,
            "central.invite.create",
            None,
            Some("central_invite"),
            req.handle.as_deref(),
        )
        .await;
    json_response(
        StatusCode::CREATED,
        serde_json::json!({ "code": invite.code }),
    )
}

pub(super) async fn list_accounts(State(state): State<CentralAdminState>) -> Response {
    match state.storage.list_central_accounts().await {
        Ok(rows) => {
            let items: Vec<serde_json::Value> = rows
                .iter()
                .map(|r| {
                    serde_json::json!({
                        "id": r.id,
                        "handle": r.handle,
                        "display_name": r.display_name,
                        "created_at": r.created_at,
                        "devices": r.devices,
                    })
                })
                .collect();
            json_response(StatusCode::OK, serde_json::json!({ "accounts": items }))
        }
        Err(e) => json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            serde_json::json!({"error": e.to_string()}),
        ),
    }
}

async fn find_account(
    state: &CentralAdminState,
    id: &str,
) -> Option<crate::domain::storage::central::CentralAccountRow> {
    state
        .storage
        .list_central_accounts()
        .await
        .ok()?
        .into_iter()
        .find(|r| r.id == id)
}

pub(super) async fn revoke_account(
    State(state): State<CentralAdminState>,
    Path(id): Path<String>,
) -> Response {
    if find_account(&state, &id).await.is_none() {
        return json_response(
            StatusCode::NOT_FOUND,
            serde_json::json!({"error": "account not found"}),
        );
    }
    match state.storage.revoke_central_account(&id).await {
        Ok(n) => {
            let _ = state
                .storage
                .append_audit_log(
                    AUDIT_GUILD,
                    AUDIT_ACTOR,
                    "central.account.revoke",
                    Some(&id),
                    Some("central_account"),
                    None,
                )
                .await;
            json_response(
                StatusCode::OK,
                serde_json::json!({ "account_id": id, "revoked_devices": n }),
            )
        }
        Err(e) => json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            serde_json::json!({"error": e.to_string()}),
        ),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SetAdminBody {
    grant: bool,
}

pub(super) async fn set_admin(
    State(state): State<CentralAdminState>,
    Path(id): Path<String>,
    body: Result<Json<SetAdminBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Json(req) = match body {
        Ok(v) => v,
        // Preserves the rejection status (400 malformed JSON, 413 over the body limit).
        Err(e) => return e.into_response(),
    };
    if find_account(&state, &id).await.is_none() {
        return json_response(
            StatusCode::NOT_FOUND,
            serde_json::json!({"error": "account not found"}),
        );
    }
    let result = if req.grant {
        state.storage.grant_node_admin(&id).await
    } else {
        state.storage.revoke_node_admin(&id).await.map(|_| ())
    };
    if let Err(e) = result {
        return json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            serde_json::json!({"error": e.to_string()}),
        );
    }
    let _ = state
        .storage
        .append_audit_log(
            AUDIT_GUILD,
            AUDIT_ACTOR,
            if req.grant {
                "central.account.admin_grant"
            } else {
                "central.account.admin_revoke"
            },
            Some(&id),
            Some("central_account"),
            None,
        )
        .await;
    json_response(
        StatusCode::OK,
        serde_json::json!({ "account_id": id, "node_admin": req.grant }),
    )
}
