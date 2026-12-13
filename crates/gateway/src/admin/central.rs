//! Embedded Central admin HTTP API (embedded mode only).
//!
//! Contract: `docs/02-protocol/embedded-central.md` section 4. Routes are
//! mounted only when `[central] mode = "embedded"` and `admin_token` is set;
//! otherwise they 404. Auth is a bearer token compared in constant time
//! against the SHA-256 digest of the configured token. All mutations are
//! written to `audit_logs` with actor `central-admin`. Bodies are bounded to
//! 4 KiB and every response is `no-store`.

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::central::Issuer;
use crate::domain::storage::Storage;

#[path = "handlers.rs"]
mod handlers;

use handlers::{create_invite, get_issuer, list_accounts, revoke_account, set_admin};

/// Max accepted request body for admin mutations (contract: ≤ 4 KiB).
pub const MAX_ADMIN_BODY: usize = 4 * 1024;
const DEFAULT_INVITE_TTL: i64 = 600;
const MAX_INVITE_TTL: i64 = 86_400;
/// Pseudo guild id used for audit rows that are not tied to a guild.
const AUDIT_GUILD: &str = "central";
const AUDIT_ACTOR: &str = "central-admin";

/// State for the embedded Central admin router.
#[derive(Clone)]
pub struct CentralAdminState {
    token_digest: [u8; 32],
    issuer: Arc<Issuer>,
    storage: Arc<Storage>,
}

impl CentralAdminState {
    pub fn new(token: &str, issuer: Arc<Issuer>, storage: Arc<Storage>) -> Self {
        let digest = Sha256::digest(token.as_bytes());
        Self {
            token_digest: digest.into(),
            issuer,
            storage,
        }
    }
}

/// Build the admin router from gateway state, or `None` when the routes must
/// stay disabled (non-embedded mode or missing `admin_token` → 404).
pub fn router_from_gateway(gateway: &crate::net::state::State) -> Option<Router> {
    if !gateway.config.central.is_embedded() {
        return None;
    }
    let token = gateway.config.central.admin_token.as_ref()?;
    let issuer = gateway.central_issuer.as_ref()?;
    Some(router(CentralAdminState::new(
        token,
        issuer.clone(),
        gateway.storage.clone(),
    )))
}

pub fn router(state: CentralAdminState) -> Router {
    Router::<CentralAdminState>::new()
        .route("/v1/central/issuer", get(get_issuer))
        .route("/v1/central/invites", post(create_invite))
        .route("/v1/central/accounts", get(list_accounts))
        .route("/v1/central/accounts/{id}/revoke", post(revoke_account))
        .route("/v1/central/accounts/{id}/admin", post(set_admin))
        .layer(DefaultBodyLimit::max(MAX_ADMIN_BODY))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

/// Bearer-token check in constant time (both sides hashed to fixed length)
/// plus `cache-control: no-store` on every response of this router.
async fn guard(State(state): State<CentralAdminState>, req: Request, next: Next) -> Response {
    let ok = bearer_token(req.headers())
        .map(|t| token_matches(t, &state.token_digest))
        .unwrap_or(false);
    let mut res = if ok {
        next.run(req).await
    } else {
        (StatusCode::UNAUTHORIZED, "invalid or missing bearer token").into_response()
    };
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    res
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then_some(token)
}

fn token_matches(presented: &str, expected_digest: &[u8; 32]) -> bool {
    let digest = Sha256::digest(presented.as_bytes());
    bool::from(digest[..].ct_eq(expected_digest))
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn json_response(status: StatusCode, body: serde_json::Value) -> axum::response::Response {
    (status, Json(body)).into_response()
}
