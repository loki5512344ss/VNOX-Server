//! Embedded Central: invite-based device enrollment (pre-auth).
//! Contract: `docs/02-protocol/embedded-central.md`.

use anyhow::{Result, bail};

use crate::handler::Ctx;
use crate::net::outbound::ServerMessage;
use crate::proto::v5::{self, BindInvite, Error, ErrorCode};

pub async fn handle<S: crate::net::outbound::MessageSink + Send>(
    ctx: &mut Ctx<'_, S>,
    _request_id: u64,
    req: BindInvite,
) -> Result<()> {
    let message = match bind(ctx, &req).await {
        Ok((account_id, proof)) => ServerMessage::BindInviteResult(v5::BindInviteResult {
            account_id,
            account_proof: proof,
        }),
        Err(e) => ServerMessage::ErrorV5(Error {
            code: ErrorCode::InvalidRequest as i32,
            message: e.to_string().chars().take(256).collect(),
            retry_after_ms: 0,
            protocol_min: 0,
            protocol_max: 0,
        }),
    };
    ctx.outbound.send(message).await
}

async fn bind(
    ctx: &Ctx<'_, impl crate::net::outbound::MessageSink>,
    req: &BindInvite,
) -> Result<(String, Vec<u8>)> {
    let issuer = ctx
        .state
        .central_issuer
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("embedded Central is not enabled on this node"))?;
    if req.code.len() != 32 || !req.code.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("invalid invite code");
    }
    if req.device_public_key.len() != 32 {
        bail!("invalid device key");
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;
    let handle = ctx
        .state
        .storage
        .take_central_invite(&req.code, now)
        .await?
        .ok_or_else(|| anyhow::anyhow!("invite code is invalid, used or expired"))?;
    let device_key_hex = hex::encode(&req.device_public_key);
    let first = ctx.state.storage.central_account_count().await? == 0;
    let account_id = ctx
        .state
        .storage
        .create_central_account(Some(handle), &device_key_hex, now)
        .await?;
    if first {
        ctx.state.storage.grant_node_admin(&account_id).await?;
    }
    let claims = serde_json::json!({
        "version": 1,
        "issuer": issuer.id.to_string(),
        "subject": account_id,
        "public_key": device_key_hex,
        "issued_at": now,
        "expires_at": now + 600,
        "audience": "vnox-gateway",
    });
    let claims_bytes = serde_json::to_vec(&claims)?;
    let signature = issuer.sign_account_claims(&claims_bytes);
    let envelope = serde_json::json!({
        "claims": hex::encode(&claims_bytes),
        "signature": hex::encode(&signature),
    });
    Ok((account_id, serde_json::to_vec(&envelope)?))
}
