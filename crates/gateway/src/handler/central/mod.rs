//! Embedded Central: invite-based device enrollment (pre-auth).
//! Contract: `docs/02-protocol/embedded-central.md`.

use anyhow::{Result, bail};
use prost::Message;

use crate::handler::Ctx;
use crate::proto::{InviteBind, InviteResult, Phase1Error, invite_result};

pub async fn handle<S: crate::net::outbound::MessageSink + Send>(
    ctx: &mut Ctx<'_, S>,
    payload: &[u8],
) -> Result<()> {
    let req = InviteBind::decode(payload)?;
    let result = bind(ctx, &req).await;
    let reply = match result {
        Ok((account_id, proof)) => InviteResult {
            request_id: String::new(),
            outcome: Some(invite_result::Outcome::Result(
                crate::proto::InviteBindReply {
                    account_id,
                    account_proof: proof,
                },
            )),
        },
        Err(e) => InviteResult {
            request_id: String::new(),
            outcome: Some(invite_result::Outcome::Error(Phase1Error {
                code: 1,
                message: e.to_string(),
            })),
        },
    };
    ctx.outbound
        .send(crate::net::outbound::ServerMessage::InviteResult(reply))
        .await
}

async fn bind(
    ctx: &Ctx<'_, impl crate::net::outbound::MessageSink>,
    req: &InviteBind,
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
