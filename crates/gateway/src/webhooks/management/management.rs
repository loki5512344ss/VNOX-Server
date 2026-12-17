//! Management is available only inside an authenticated encrypted LNEx session.
use super::{now_ms, policy, secrets};
use crate::{
    domain::{permissions::Permissions, storage::webhooks::Hook},
    handler::Ctx,
    net::state::State,
    proto::v5::{
        self, CreateWebhook, CreateWebhookResult, ErrorCode, ListWebhooks, ListWebhooksResult,
        RevokeWebhook, RevokeWebhookResult, RotateWebhook, RotateWebhookResult, WebhookDirection,
        WebhookInfo, WebhookProvider,
    },
};
use anyhow::Result;
use prost::Message;

pub enum Request {
    Create(CreateWebhook),
    List(ListWebhooks),
    Rotate(RotateWebhook),
    Revoke(RevokeWebhook),
}

pub async fn authorize(state: &State, user: &str, channel: &str) -> Result<Option<String>> {
    let Some((guild_id, owner, memberships)) = state.storage.webhook_scope(channel, user).await?
    else {
        return Ok(None);
    };
    if owner == user {
        return Ok(Some(guild_id));
    }
    if memberships == 0 {
        return Ok(None);
    }
    let roles = state.storage.get_user_role_perms(&guild_id, user).await?;
    Ok(Permissions::from_role_perms(&roles)
        .has(Permissions::MANAGE_WEBHOOKS)
        .then_some(guild_id))
}

fn direction_wire(value: &str) -> i32 {
    match value {
        "incoming" => WebhookDirection::Incoming as i32,
        "outgoing" => WebhookDirection::Outgoing as i32,
        _ => WebhookDirection::Unspecified as i32,
    }
}
fn provider_wire(value: &str) -> i32 {
    match value {
        "generic" => WebhookProvider::Generic as i32,
        "github" => WebhookProvider::Github as i32,
        _ => WebhookProvider::Unspecified as i32,
    }
}
fn direction_storage(value: i32) -> Option<&'static str> {
    match WebhookDirection::try_from(value).ok()? {
        WebhookDirection::Incoming => Some("incoming"),
        WebhookDirection::Outgoing => Some("outgoing"),
        WebhookDirection::Unspecified => None,
    }
}
fn provider_storage(value: i32) -> Option<&'static str> {
    match WebhookProvider::try_from(value).ok()? {
        WebhookProvider::Generic => Some("generic"),
        WebhookProvider::Github => Some("github"),
        WebhookProvider::Unspecified => None,
    }
}
fn info(h: &Hook) -> WebhookInfo {
    WebhookInfo {
        id: h.id.clone(),
        channel_id: h.channel_id.clone(),
        name: h.name.clone(),
        direction: direction_wire(&h.direction),
        provider: provider_wire(&h.provider),
        endpoint: h.endpoint.clone(),
        created_at: h.created_at,
        revoked: h.revoked_at.is_some(),
        suspended_reason: h.suspended_reason.clone().unwrap_or_default(),
    }
}

pub async fn handle<S: crate::net::outbound::MessageSink>(
    ctx: &mut Ctx<'_, S>,
    session_id: &str,
    request: Request,
) -> Result<()> {
    let encoded_len = match &request {
        Request::Create(value) => value.encoded_len(),
        Request::List(value) => value.encoded_len(),
        Request::Rotate(value) => value.encoded_len(),
        Request::Revoke(value) => value.encoded_len(),
    };
    let Some(session) = crate::domain::session::get(&ctx.state.sessions, session_id).await else {
        return Ok(());
    };
    if encoded_len > 8192 {
        return error(
            ctx,
            ErrorCode::InvalidRequest,
            "webhook management payload too large",
        )
        .await;
    }
    if !ctx.state.rate_limiter.try_consume(session_id) {
        return error(ctx, ErrorCode::RateLimited, "rate limited").await;
    }
    let is_create = matches!(&request, Request::Create(_));
    let is_revoke = matches!(&request, Request::Revoke(_));
    let (is_list, create, hook_id, request_channel) = match &request {
        Request::Create(value) => (false, Some(value), None, Some(value.channel_id.as_str())),
        Request::List(value) => (true, None, None, Some(value.channel_id.as_str())),
        Request::Rotate(value) => (false, None, Some(&value.id), None),
        Request::Revoke(value) => (false, None, Some(&value.id), None),
    };
    let existing = if let Some(id) = hook_id {
        ctx.state.storage.hook(id).await?
    } else {
        None
    };
    let channel = existing
        .as_ref()
        .map(|h| h.channel_id.clone())
        .or_else(|| request_channel.map(str::to_owned))
        .unwrap_or_default();
    let Some(guild) = authorize(ctx.state, &session.user_id, &channel).await? else {
        return error(ctx, ErrorCode::Forbidden, "permission denied").await;
    };
    if is_list {
        let hooks = ctx
            .state
            .storage
            .hooks(&channel)
            .await?
            .iter()
            .map(info)
            .collect();
        return ctx
            .outbound
            .send(crate::net::outbound::ServerMessage::ListWebhooksResult(
                ListWebhooksResult { hooks },
            ))
            .await;
    }
    let mut secret = String::new();
    let mut created_rotate = true;
    let hook = if let Some(req) = create {
        let direction = direction_storage(req.direction);
        let provider = provider_storage(req.provider);
        if req.name.trim().is_empty()
            || req.name.chars().count() > 64
            || req.name.chars().any(char::is_control)
        {
            return error(ctx, ErrorCode::InvalidRequest, "invalid name").await;
        }
        if !matches!(
            (direction, provider),
            (Some("incoming"), Some("generic" | "github")) | (Some("outgoing"), Some("generic"))
        ) {
            return error(ctx, ErrorCode::InvalidRequest, "unsupported webhook type").await;
        }
        if direction == Some("outgoing") && policy::endpoint(&req.endpoint).is_err() {
            return error(
                ctx,
                ErrorCode::InvalidRequest,
                "HTTPS public endpoint required; no credentials/query/fragment",
            )
            .await;
        }
        let id = uuid::Uuid::new_v4().to_string();
        secret = secrets::new_secret();
        let sealed = if direction == Some("outgoing") || provider == Some("github") {
            let Some(key) = ctx.state.webhooks.key() else {
                return error(
                    ctx,
                    ErrorCode::Internal,
                    "webhook master key not configured",
                )
                .await;
            };
            secrets::seal(key, &id, &secret)?
        } else {
            Vec::new()
        };
        let h = Hook {
            id,
            channel_id: channel.clone(),
            guild_id: guild,
            creator_id: session.user_id,
            name: req.name.clone(),
            direction: direction.unwrap_or_default().into(),
            provider: provider.unwrap_or_default().into(),
            endpoint: if direction == Some("outgoing") {
                req.endpoint.clone()
            } else {
                String::new()
            },
            token_hash: secrets::digest(secret.as_bytes()),
            sealed_secret: sealed,
            created_at: now_ms(),
            revoked_at: None,
            suspended_reason: None,
        };
        if let Err(problem) = ctx.state.storage.insert_hook(&h).await {
            let (code, message) = if problem.to_string() == "channel webhook limit reached" {
                (ErrorCode::RateLimited, "channel webhook limit reached")
            } else {
                (ErrorCode::Internal, "webhook creation failed")
            };
            return error(ctx, code, message).await;
        }
        h
    } else {
        let Some(mut h) = existing.filter(|h| h.revoked_at.is_none()) else {
            return error(ctx, ErrorCode::InvalidRequest, "webhook not found").await;
        };
        if is_revoke {
            ctx.state.storage.revoke_hook(&h.id).await?;
            h.revoked_at = Some(now_ms());
            created_rotate = false;
        } else {
            secret = secrets::new_secret();
            let sealed = if h.direction == "outgoing" || h.provider == "github" {
                let Some(key) = ctx.state.webhooks.key() else {
                    return error(
                        ctx,
                        ErrorCode::Internal,
                        "webhook master key not configured",
                    )
                    .await;
                };
                secrets::seal(key, &h.id, &secret)?
            } else {
                Vec::new()
            };
            ctx.state
                .storage
                .rotate_hook(&h.id, &secrets::digest(secret.as_bytes()), &sealed)
                .await?;
            h.suspended_reason = None;
        }
        h
    };
    if created_rotate {
        if is_create {
            return ctx
                .outbound
                .send(crate::net::outbound::ServerMessage::CreateWebhookResult(
                    CreateWebhookResult {
                        hook: Some(info(&hook)),
                        secret,
                    },
                ))
                .await;
        }
        return ctx
            .outbound
            .send(crate::net::outbound::ServerMessage::RotateWebhookResult(
                RotateWebhookResult {
                    hook: Some(info(&hook)),
                    secret,
                },
            ))
            .await;
    }
    ctx.outbound
        .send(crate::net::outbound::ServerMessage::RevokeWebhookResult(
            RevokeWebhookResult {
                hook: Some(info(&hook)),
            },
        ))
        .await
}

async fn error<S: crate::net::outbound::MessageSink>(
    ctx: &mut Ctx<'_, S>,
    code: ErrorCode,
    msg: &str,
) -> Result<()> {
    ctx.outbound
        .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
            code: code as i32,
            message: msg.chars().take(256).collect(),
            retry_after_ms: 0,
            protocol_min: 0,
            protocol_max: 0,
        }))
        .await
}
