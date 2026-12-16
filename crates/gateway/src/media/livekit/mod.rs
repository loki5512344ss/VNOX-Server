//! MediaSession command (LNEx 0x0258/0x0259): LiveKit voice token issuance.
//!
//! Contract: docs/02-protocol/livekit-token.md. Without a `[livekit]` config the
//! gateway answers `not supported`; with one it issues a minimal one-room JWT.
//! Results are addressed to the requesting session only and never logged.
use anyhow::Result;
use prost::Message;
use std::collections::HashMap;
use tokio::sync::Mutex;

use crate::{
    domain::{
        channels::{self, ChannelKind},
        permissions::Permissions,
        session,
    },
    handler::Ctx,
    net::outbound::ServerMessage,
    proto::{
        MediaSessionReply, MediaSessionRequest, MediaSessionResult, Phase1Error,
        media_session_result,
    },
};

#[path = "config.rs"]
pub mod config;
#[path = "token.rs"]
pub mod token;

const MAX_REQUEST_BYTES: usize = 4 * 1024;
const MAX_REQUEST_ID: usize = 128;
const MAX_CHANNEL_ID: usize = 128;
// Error vocabulary is the single v5 ErrorCode enum (legacy result bodies still carry
// the numeric Phase1ErrorCode; the conversion lives here at the handler boundary).
use crate::proto::v5::ErrorCode;
const ERR_INVALID_REQUEST: ErrorCode = ErrorCode::InvalidRequest;
const ERR_CAPABILITY_REQUIRED: ErrorCode = ErrorCode::CapabilityRequired;
const ERR_UNAUTHORIZED: ErrorCode = ErrorCode::AuthFailed;
const ERR_FORBIDDEN: ErrorCode = ErrorCode::Forbidden;
const ERR_NOT_FOUND: ErrorCode = ErrorCode::NotFound;
const ERR_RATE_LIMITED: ErrorCode = ErrorCode::RateLimited;
const ERR_INTERNAL: ErrorCode = ErrorCode::Internal;
const ERR_NOT_SUPPORTED: ErrorCode = ErrorCode::NotSupported;

fn legacy_code(code: ErrorCode) -> i32 {
    match code {
        ErrorCode::Unspecified => 0,
        ErrorCode::InvalidRequest => 1,
        ErrorCode::CapabilityRequired => 2,
        ErrorCode::AuthFailed => 3,
        ErrorCode::Forbidden => 5,
        ErrorCode::NotFound => 6,
        ErrorCode::Conflict => 7,
        ErrorCode::QuotaExceeded => 9,
        ErrorCode::RateLimited => 10,
        ErrorCode::NotSupported => 12,
        _ => 11,
    }
}

fn error(code: ErrorCode, message: &str) -> Phase1Error {
    Phase1Error {
        code: legacy_code(code),
        message: message.into(),
    }
}

/// Per-room generation counter used for revocation checks.
#[derive(Default)]
pub struct Runtime {
    generations: Mutex<HashMap<String, u64>>,
}

impl Runtime {
    pub fn new() -> Self {
        Self::default()
    }

    async fn next_generation(&self, room: &str) -> u64 {
        let mut generations = self.generations.lock().await;
        let entry = generations.entry(room.to_owned()).or_insert(0);
        *entry += 1;
        *entry
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

async fn run<S: crate::net::outbound::MessageSink>(
    ctx: &Ctx<'_, S>,
    session_id: &str,
    request: Option<MediaSessionRequest>,
) -> std::result::Result<MediaSessionReply, Phase1Error> {
    let Some((url, api_key, api_secret)) = ctx.state.config.livekit.active() else {
        return Err(error(
            ERR_NOT_SUPPORTED,
            "livekit voice is not supported on this gateway",
        ));
    };
    let request = request
        .filter(|r| {
            !r.request_id.is_empty()
                && r.request_id.len() <= MAX_REQUEST_ID
                && !r.channel_id.is_empty()
                && r.channel_id.len() <= MAX_CHANNEL_ID
        })
        .ok_or_else(|| error(ERR_INVALID_REQUEST, "invalid media session request"))?;
    let sess = session::get(&ctx.state.sessions, session_id)
        .await
        .ok_or_else(|| error(ERR_UNAUTHORIZED, "unknown session"))?;
    if !sess
        .capabilities
        .contains(&crate::proto::v5::Capability::LivekitVoice)
    {
        return Err(error(
            ERR_CAPABILITY_REQUIRED,
            "livekit_voice_v1 was not negotiated",
        ));
    }
    // Token issuance shares the session chat rate-limit bucket.
    if !ctx.state.rate_limiter.try_consume(session_id) {
        return Err(error(ERR_RATE_LIMITED, "rate limited"));
    }
    let Some(channel) = channels::get_channel(&ctx.state.channels, &request.channel_id).await
    else {
        return Err(error(ERR_NOT_FOUND, "channel not found"));
    };
    if channel.kind != ChannelKind::Voice {
        return Err(error(ERR_FORBIDDEN, "not a voice channel"));
    }
    // The request is valid only for the session's currently joined voice channel.
    let joined = sess.voice_channel_id.as_deref() == Some(request.channel_id.as_str())
        && channels::members(&ctx.state.channels, &request.channel_id)
            .await
            .contains(&sess.session_id);
    if !joined {
        return Err(error(ERR_FORBIDDEN, "join the voice channel first"));
    }
    if ctx
        .state
        .storage
        .is_banned(&sess.user_id)
        .await
        .map_err(|_| error(ERR_INTERNAL, "internal error"))?
    {
        return Err(error(ERR_FORBIDDEN, "banned"));
    }
    let can_publish = match &channel.guild_id {
        Some(guild) => {
            let owner = ctx
                .state
                .storage
                .get_guild(guild)
                .await
                .map_err(|_| error(ERR_INTERNAL, "internal error"))?
                .is_some_and(|g| g.owner_id == sess.user_id);
            let perms = ctx
                .state
                .storage
                .get_user_role_perms(guild, &sess.user_id)
                .await
                .map_err(|_| error(ERR_INTERNAL, "internal error"))?;
            owner || Permissions::from_role_perms(&perms).has(Permissions::VOICE_SPEAK)
        }
        None => true,
    };
    // Listen right: channel membership and not banned; there is no VOICE_LISTEN
    // permission, so every admitted member may subscribe.
    let can_subscribe = true;
    // The gateway picks room and participant identity; client values are ignored.
    let room = format!("voice-{}", request.channel_id);
    let generation = ctx.state.livekit.next_generation(&room).await;
    let now = unix_now();
    let (jwt, expires_at) = token::issue(
        api_key,
        api_secret,
        &room,
        &sess.user_id,
        can_publish,
        can_subscribe,
        now,
    )
    .map_err(|_| error(ERR_INTERNAL, "internal error"))?;
    Ok(MediaSessionReply {
        channel_id: request.channel_id,
        url: url.to_owned(),
        token: jwt,
        room,
        participant_identity: sess.user_id,
        expires_at,
        generation,
    })
}

/// Handle MediaSessionRequest (0x0258), replying on the same outbound.
///
/// # Errors
/// Propagates transport write failures; application errors are sent as
/// MediaSessionResult error outcomes.
pub async fn handle<S: crate::net::outbound::MessageSink>(
    ctx: &mut Ctx<'_, S>,
    session_id: &str,
    payload: &[u8],
) -> Result<()> {
    // Check ORIGINAL bytes before prost can allocate for unknown/repeated fields.
    let decoded = if payload.len() <= MAX_REQUEST_BYTES {
        MediaSessionRequest::decode(payload).ok()
    } else {
        None
    };
    let request_id = decoded
        .as_ref()
        .map(|r| r.request_id.clone())
        .unwrap_or_default();
    let outcome = match run(ctx, session_id, decoded).await {
        Ok(reply) => media_session_result::Outcome::Result(reply),
        Err(e) => media_session_result::Outcome::Error(e),
    };
    ctx.outbound
        .send(ServerMessage::MediaSessionResult(MediaSessionResult {
            request_id,
            outcome: Some(outcome),
        }))
        .await
}

#[cfg(test)]
#[path = "../../../tests/unit/media/livekit_handler.rs"]
mod tests;
