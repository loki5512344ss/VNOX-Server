use super::{
    ANSWER, ChannelKind, Ctx, ICE, MediaControl, MediaEvent, OFFER, Permissions, Result, Route,
    START, STOP, SignalBudget, State, UNWATCH, WATCH, channels, send, session, validate,
};
use crate::proto::v5;
use prost::Message;

pub(super) struct Rejection {
    code: v5::ErrorCode,
    message: String,
}

impl Rejection {
    fn new(code: v5::ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<anyhow::Error> for Rejection {
    fn from(error: anyhow::Error) -> Self {
        Self::new(v5::ErrorCode::Forbidden, error.to_string())
    }
}

fn forbidden(message: &str) -> Rejection {
    Rejection::new(v5::ErrorCode::Forbidden, message)
}

/// Invoked only by authenticated LNEx dispatch, never by an HTTP endpoint.
pub async fn handle<S: crate::net::outbound::MessageSink>(
    ctx: &mut Ctx<'_, S>,
    sender: &str,
    request: v5::ControlMedia,
) -> Result<()> {
    if request.encoded_len() > 67_000 {
        return ctx
            .outbound
            .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
                code: v5::ErrorCode::PayloadTooLarge as i32,
                message: "media: media control too large".into(),
                retry_after_ms: 0,
                protocol_min: 0,
                protocol_max: 0,
            }))
            .await;
    }
    let outcome = authorize_and_apply(ctx.state, sender, &request).await;
    match outcome {
        Ok(routes) => {
            send(ctx.state, routes);
            ctx.outbound
                .send(crate::net::outbound::ServerMessage::ControlMediaResult(
                    v5::ControlMediaResult {},
                ))
                .await
        }
        Err(error) => {
            ctx.outbound
                .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
                    code: error.code as i32,
                    message: format!("media: {}", error.message)
                        .chars()
                        .take(256)
                        .collect(),
                    retry_after_ms: 0,
                    protocol_min: 0,
                    protocol_max: 0,
                }))
                .await
        }
    }
}

pub(super) async fn authorize_and_apply(
    state: &State,
    sender: &str,
    req: &MediaControl,
) -> std::result::Result<Vec<Route>, Rejection> {
    validate(req)
        .map_err(|error| Rejection::new(v5::ErrorCode::InvalidRequest, error.to_string()))?;
    {
        let mut rates = state.media.rates.lock().await;
        let budget = rates.entry(sender.into()).or_insert(SignalBudget {
            updated: std::time::Instant::now(),
            tokens: 64.0,
        });
        if !budget.consume() {
            return Err(Rejection::new(
                v5::ErrorCode::RateLimited,
                "media control rate exceeded",
            ));
        }
    }
    // Shared authorization lease covers fresh guild/channel checks and mutation.
    // It is dropped on return before the caller performs any socket I/O.
    let _access = state.access.read().await;
    let session = session::get(&state.sessions, sender)
        .await
        .ok_or_else(|| forbidden("session expired"))?;
    let channel = channels::get_channel(&state.channels, &req.channel_id)
        .await
        .ok_or_else(|| forbidden("voice channel unavailable"))?;
    if channel.kind != ChannelKind::Voice || !channel.members.contains(sender) {
        return Err(forbidden("voice membership required"));
    }
    if let Some(guild) = channel.guild_id.as_deref() {
        if !state
            .storage
            .list_user_guilds(&session.user_id)
            .await?
            .iter()
            .any(|item| item.id == guild)
        {
            return Err(forbidden("guild membership required"));
        }
        if req.action == START {
            let owner = state
                .storage
                .get_guild(guild)
                .await?
                .is_some_and(|g| g.owner_id == session.user_id);
            let perms = state
                .storage
                .get_user_role_perms(guild, &session.user_id)
                .await?;
            if !owner && !Permissions::from_role_perms(&perms).has(Permissions::VOICE_SPEAK) {
                return Err(forbidden("VOICE_SPEAK permission required"));
            }
        }
    }
    // Hold current channel membership through the runtime mutation; leave/revoke
    // uses the same ordering (membership first, then media) to prevent resurrection.
    let channels = state.channels.read().await;
    let channel = channels
        .get(&req.channel_id)
        .ok_or_else(|| forbidden("voice channel unavailable"))?;
    if !channel.members.contains(sender) {
        return Err(forbidden("voice membership revoked"));
    }
    let routes = state
        .media
        .apply(sender, &session.user_id, req, &channel.members)
        .await?;
    Ok(routes)
}

/// Delivery-time membership check prevents queued SDP/ICE escaping after a leave.
pub async fn may_deliver(state: &State, recipient: &str, event: &MediaEvent) -> bool {
    if event.action == STOP || event.action == UNWATCH {
        return true;
    }
    let channels = state.channels.read().await;
    let Some(channel) = channels.get(&event.channel_id) else {
        return false;
    };
    if channel.kind != ChannelKind::Voice
        || !channel.members.contains(recipient)
        || !channel.members.contains(&event.sender_session_id)
    {
        return false;
    }
    let shares = state.media.shares.lock().await;
    let Some(share) = shares.get(&event.share_id) else {
        return false;
    };
    if share.channel != event.channel_id || !channel.members.contains(&share.owner) {
        return false;
    }
    match event.action {
        START => true,
        WATCH | OFFER | ANSWER | ICE => {
            (share.owner == recipient && share.viewers.contains(&event.sender_session_id))
                || (share.owner == event.sender_session_id && share.viewers.contains(recipient))
        }
        _ => false,
    }
}
