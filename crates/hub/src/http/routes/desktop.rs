//! Browser-approved desktop enrollment. All bearer secrets stay outside browser URLs.
use super::{authorized, failure};
use crate::{auth::store, web::HubState};
use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

const REQUEST_TTL: i64 = 600;
const DEVICE_TTL: i64 = 30 * 24 * 3600;
const PROOF_TTL: i64 = 600;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Start {
    public_key: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Code {
    code: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Device {
    device_secret: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Refresh {
    refresh_secret: String,
}

pub(super) fn secret_shape(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn available(state: &HubState, headers: &HeaderMap) -> bool {
    state.auth.allow_directory_read(&super::client_ip(headers))
}
async fn cleanup(state: &HubState) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM desktop_authorizations WHERE expires_at<=?")
        .bind(store::now())
        .execute(&state.database)
        .await?;
    sqlx::query("DELETE FROM desktop_devices WHERE expires_at<=?")
        .bind(store::now())
        .execute(&state.database)
        .await?;
    Ok(())
}

pub(super) async fn start(
    State(state): State<Arc<HubState>>,
    headers: HeaderMap,
    Json(body): Json<Start>,
) -> Response {
    if !available(&state, &headers) {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    let valid_key = hex::decode(&body.public_key)
        .ok()
        .and_then(|b| <[u8; 32]>::try_from(b).ok())
        .and_then(|b| ed25519_dalek::VerifyingKey::from_bytes(&b).ok());
    if !secret_shape(&body.public_key) || valid_key.is_none() {
        return failure(StatusCode::BAD_REQUEST, "invalid_public_key");
    }
    if cleanup(&state).await.is_err() {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    }
    let device_secret = store::token();
    let code = store::token();
    let expires_at = store::now() + REQUEST_TTL;
    // The SQL capacity guard and insert are atomic even across concurrent requests.
    let result=sqlx::query("INSERT INTO desktop_authorizations(device_hash,code_hash,public_key,expires_at) SELECT ?,?,?,? WHERE (SELECT COUNT(*) FROM desktop_authorizations)<4096")
        .bind(store::hash(&device_secret)).bind(store::hash(&code)).bind(&body.public_key).bind(expires_at).execute(&state.database).await;
    if !matches!(result,Ok(r) if r.rows_affected()==1) {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    }
    let Ok(mut uri) = state.auth.origin.join("desktop") else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later");
    };
    uri.query_pairs_mut().append_pair("code", &code);
    Json(json!({"device_secret":device_secret,"user_code":code,"verification_uri":uri,"expires_at":expires_at,"interval":5})).into_response()
}

pub(super) async fn request(
    State(state): State<Arc<HubState>>,
    headers: HeaderMap,
    Query(body): Query<Code>,
) -> Response {
    if !available(&state, &headers) {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    if !secret_shape(&body.code) {
        return failure(StatusCode::BAD_REQUEST, "invalid_code");
    }
    let row: Result<Option<(String,i64,bool)>,_>=sqlx::query_as("SELECT public_key,expires_at,user_id IS NOT NULL FROM desktop_authorizations WHERE code_hash=? AND expires_at>?")
        .bind(store::hash(&body.code)).bind(store::now()).fetch_optional(&state.database).await;
    match row {
        Ok(Some((public_key, expires_at, approved))) => {
            Json(json!({"public_key":public_key,"expires_at":expires_at,"approved":approved}))
                .into_response()
        }
        Ok(None) => failure(StatusCode::GONE, "request_expired"),
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    }
}

pub(super) async fn approve(
    State(state): State<Arc<HubState>>,
    headers: HeaderMap,
    Json(body): Json<Code>,
) -> Response {
    let user = match authorized(&state, &headers).await {
        Ok((user, _)) => user,
        Err(response) => return *response,
    };
    if !available(&state, &headers) {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    if !secret_shape(&body.code) {
        return failure(StatusCode::BAD_REQUEST, "invalid_code");
    }
    // Approval cannot replace an account already bound to this request.
    match sqlx::query("UPDATE desktop_authorizations SET user_id=? WHERE code_hash=? AND expires_at>? AND user_id IS NULL")
        .bind(user.user_id).bind(store::hash(&body.code)).bind(store::now()).execute(&state.database).await {
        Ok(r) if r.rows_affected()==1=>Json(json!({"approved":true})).into_response(),
        Ok(_)=>failure(StatusCode::GONE,"request_expired"),
        Err(_)=>failure(StatusCode::SERVICE_UNAVAILABLE,"try_later"),
    }
}

#[derive(Serialize)]
struct Claims<'a> {
    version: u32,
    issuer: String,
    subject: &'a str,
    public_key: &'a str,
    issued_at: i64,
    expires_at: i64,
    audience: &'static str,
    display_name: String,
    avatar_url: Option<String>,
}
async fn proof(state: &HubState, user: &str, key: &str) -> anyhow::Result<serde_json::Value> {
    let now = store::now();
    let profile = account(state, user).await?;
    let claims = serde_json::to_vec(&Claims {
        display_name: profile.display_name,
        avatar_url: profile.avatar_url,
        version: 1,
        issuer: state.issuer.id.to_string(),
        subject: user,
        public_key: key,
        issued_at: now,
        expires_at: now + PROOF_TTL,
        audience: "vnox-gateway",
    })?;
    Ok(
        json!({"claims":hex::encode(&claims),"signature":hex::encode(state.issuer.sign_account_claims(&claims))}),
    )
}
#[derive(Serialize, sqlx::FromRow)]
pub(super) struct DesktopUser {
    user_id: String,
    handle: String,
    display_name: String,
    avatar_url: Option<String>,
}
pub(super) async fn account(state: &HubState, user: &str) -> anyhow::Result<DesktopUser> {
    Ok(sqlx::query_as("SELECT a.user_id,a.handle,a.display_name,COALESCE('/v1/avatars/'||v.id,'/v1/avatars/default-v2/'||a.user_id) AS avatar_url FROM accounts a LEFT JOIN avatars v ON v.user_id=a.user_id WHERE a.user_id=?").bind(user).fetch_one(&state.database).await?)
}

pub(super) async fn poll(
    State(state): State<Arc<HubState>>,
    headers: HeaderMap,
    Json(body): Json<Device>,
) -> Response {
    if !available(&state, &headers) {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    if !secret_shape(&body.device_secret) {
        return failure(StatusCode::BAD_REQUEST, "invalid_request");
    }
    let result:anyhow::Result<Option<serde_json::Value>>=async {
        let mut tx=state.database.begin().await?;
        let row:Option<(String,Option<String>,i64)>=sqlx::query_as("SELECT public_key,user_id,expires_at FROM desktop_authorizations WHERE device_hash=?")
            .bind(store::hash(&body.device_secret)).fetch_optional(&mut *tx).await?;
        let Some((key,user,expires))=row else {anyhow::bail!("expired")};
        anyhow::ensure!(expires>store::now(),"expired");
        let Some(user)=user else {return Ok(None)};
        let removed=sqlx::query("DELETE FROM desktop_authorizations WHERE device_hash=?").bind(store::hash(&body.device_secret)).execute(&mut *tx).await?;
        anyhow::ensure!(removed.rows_affected()==1,"consumed");
        let refresh=store::token();
        sqlx::query("INSERT INTO desktop_devices(refresh_hash,device_hash,public_key,user_id,created_at,expires_at) VALUES(?,?,?,?,?,?)")
            .bind(store::hash(&refresh)).bind(store::hash(&body.device_secret)).bind(&key).bind(&user).bind(store::now()).bind(store::now()+DEVICE_TTL).execute(&mut *tx).await?;
        let user_account:DesktopUser=sqlx::query_as("SELECT a.user_id,a.handle,a.display_name,COALESCE('/v1/avatars/'||v.id,'/v1/avatars/default-v2/'||a.user_id) AS avatar_url FROM accounts a LEFT JOIN avatars v ON v.user_id=a.user_id WHERE a.user_id=?").bind(&user).fetch_one(&mut *tx).await?;
        let result=json!({"account_proof":proof(&state,&user,&key).await?,"refresh_secret":refresh,"expires_at":store::now()+PROOF_TTL,"user":user_account});
        tx.commit().await?;
        Ok(Some(result))
    }.await;
    match result {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => (StatusCode::ACCEPTED, Json(json!({"status":"pending"}))).into_response(),
        Err(_) => failure(StatusCode::GONE, "request_expired"),
    }
}

pub(super) async fn cancel(
    State(state): State<Arc<HubState>>,
    Json(body): Json<Device>,
) -> Response {
    if !secret_shape(&body.device_secret) {
        return failure(StatusCode::BAD_REQUEST, "invalid_request");
    }
    let result: anyhow::Result<()> = async {
        let mut tx = state.database.begin().await?;
        sqlx::query("DELETE FROM desktop_authorizations WHERE device_hash=?")
            .bind(store::hash(&body.device_secret))
            .execute(&mut *tx)
            .await?;
        // A concurrent successful poll may already have consumed the request. The
        // pairing secret still revokes that enrollment, including a lost HTTP reply.
        sqlx::query("DELETE FROM desktop_devices WHERE device_hash=?")
            .bind(store::hash(&body.device_secret))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    }
}

pub(super) async fn refresh(
    State(state): State<Arc<HubState>>,
    headers: HeaderMap,
    Json(body): Json<Refresh>,
) -> Response {
    if !available(&state, &headers) {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    if !secret_shape(&body.refresh_secret) {
        return failure(StatusCode::UNAUTHORIZED, "not_authenticated");
    }
    let row: Result<Option<(String, String)>, _> = sqlx::query_as(
        "SELECT public_key,user_id FROM desktop_devices WHERE refresh_hash=? AND expires_at>?",
    )
    .bind(store::hash(&body.refresh_secret))
    .bind(store::now())
    .fetch_optional(&state.database)
    .await;
    let Ok(Some((key, user))) = row else {
        return failure(StatusCode::UNAUTHORIZED, "not_authenticated");
    };
    let result:anyhow::Result<_>=async {Ok(json!({"account_proof":proof(&state,&user,&key).await?,"expires_at":store::now()+PROOF_TTL,"user":account(&state,&user).await?}))}.await;
    match result {
        Ok(value) => Json(value).into_response(),
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    }
}

pub(super) async fn revoke(
    State(state): State<Arc<HubState>>,
    Json(body): Json<Refresh>,
) -> Response {
    if !secret_shape(&body.refresh_secret) {
        return failure(StatusCode::BAD_REQUEST, "invalid_request");
    }
    match sqlx::query("DELETE FROM desktop_devices WHERE refresh_hash=?")
        .bind(store::hash(&body.refresh_secret))
        .execute(&state.database)
        .await
    {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    }
}
