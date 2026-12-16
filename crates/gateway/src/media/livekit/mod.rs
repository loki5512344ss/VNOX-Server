//! MediaSession command (LNEx v5 `GetMediaSession`): LiveKit voice token issuance.
//!
//! Contract: docs/02-protocol/livekit-token.md. Without a `[livekit]` config the
//! gateway answers `not supported`; with one it issues a minimal one-room JWT.
//! Results are addressed to the requesting session only and never logged.
use anyhow::Result;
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
    proto::v5::{self, ErrorCode, GetMediaSession, MediaSession},
};

#[path = "config.rs"]
pub mod config;
#[path = "token.rs"]
pub mod token;

const MAX_CHANNEL_ID: usize = 128;
const ERR_INVALID_REQUEST: ErrorCode = ErrorCode::InvalidRequest;
const ERR_CAPABILITY_REQUIRED: ErrorCode = ErrorCode::CapabilityRequired;
const ERR_UNAUTHORIZED: ErrorCode = ErrorCode::AuthFailed;
const ERR_FORBIDDEN: ErrorCode = ErrorCode::Forbidden;
const ERR_NOT_FOUND: ErrorCode = ErrorCode::NotFound;
const ERR_RATE_LIMITED: ErrorCode = ErrorCode::RateLimited;
const ERR_INTERNAL: ErrorCode = ErrorCode::Internal;
const ERR_NOT_SUPPORTED: ErrorCode = ErrorCode::NotSupported;

fn error(code: ErrorCode, message: &str) -> v5::Error {
    v5::Error {
        code: code as i32,
        message: message.chars().take(256).collect(),
        retry_after_ms: 0,
        protocol_min: 0,
        protocol_max: 0,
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
    request_id: u64,
    request: Option<GetMediaSession>,
) -> std::result::Result<MediaSession, v5::Error> {
    let Some((url, api_key, api_secret)) = ctx.state.config.livekit.active() else {
        return Err(error(
            ERR_NOT_SUPPORTED,
            "livekit voice is not supported on this gateway",
        ));
    };
    let request = request
        .filter(|r| {
            request_id != 0 && !r.channel_id.is_empty() && r.channel_id.len() <= MAX_CHANNEL_ID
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
    Ok(MediaSession {
        channel_id: request.channel_id,
        url: url.to_owned(),
        token: jwt,
        room,
        participant_identity: sess.user_id,
        expires_at,
        generation,
    })
}

/// Handle `GetMediaSession`, replying on the same outbound with `MediaSession`
/// or a top-level v5 `Error`.
///
/// # Errors
/// Propagates transport write failures; application errors are sent as v5 errors.
pub async fn handle<S: crate::net::outbound::MessageSink>(
    ctx: &mut Ctx<'_, S>,
    session_id: &str,
    request_id: u64,
    request: GetMediaSession,
) -> Result<()> {
    let message = match run(ctx, session_id, request_id, Some(request)).await {
        Ok(reply) => ServerMessage::MediaSession(reply),
        Err(e) => ServerMessage::ErrorV5(e),
    };
    ctx.outbound.send(message).await
}
