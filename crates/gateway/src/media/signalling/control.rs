use super::{
    ANSWER, AsyncRead, AsyncWrite, ChannelKind, Ctx, ICE, MediaControl, MediaEvent, Message, OFFER,
    PacketId, Permissions, Result, Route, START, STOP, SignalBudget, State, UNWATCH, WATCH, bail,
    channels, io, proto, send, session, to_payload, validate,
};

/// Invoked only by authenticated LNEx dispatch, never by an HTTP endpoint.
pub async fn handle<S: AsyncRead + AsyncWrite + Unpin>(
    ctx: &mut Ctx<'_, S>,
    sender: &str,
    payload: &[u8],
) -> Result<()> {
    let outcome = authorize_and_apply(ctx.state, sender, payload).await;
    match outcome {
        Ok(routes) => {
            send(ctx.state, routes);
            Ok(())
        }
        Err(error) => {
            io::send_frame(
                ctx.stream,
                PacketId::Error,
                ctx.seq,
                &to_payload(&proto::Error {
                    code: proto::ErrorCode::PermissionDenied as u32,
                    message: format!("media: {error}"),
                }),
            )
            .await
        }
    }
}
pub(super) async fn authorize_and_apply(
    state: &State,
    sender: &str,
    payload: &[u8],
) -> Result<Vec<Route>> {
    if payload.len() > 67_000 {
        bail!("media control too large");
    }
    let req = MediaControl::decode(payload)?;
    validate(&req)?;
    {
        let mut rates = state.media.rates.lock().await;
        let budget = rates.entry(sender.into()).or_insert(SignalBudget {
            updated: std::time::Instant::now(),
            tokens: 64.0,
        });
        if !budget.consume() {
            bail!("media control rate exceeded");
        }
    }
    // Shared authorization lease covers fresh guild/channel checks and mutation.
    // It is dropped on return before the caller performs any socket I/O.
    let _access = state.access.read().await;
    let session = session::get(&state.sessions, sender)
        .await
        .ok_or_else(|| anyhow::anyhow!("session expired"))?;
    let channel = channels::get_channel(&state.channels, &req.channel_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("voice channel unavailable"))?;
    if channel.kind != ChannelKind::Voice || !channel.members.contains(sender) {
        bail!("voice membership required");
    }
    if let Some(guild) = channel.guild_id.as_deref() {
        if !state
            .storage
            .list_user_guilds(&session.user_id)
            .await?
            .iter()
            .any(|item| item.id == guild)
        {
            bail!("guild membership required");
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
                bail!("VOICE_SPEAK permission required");
            }
        }
    }
    // Hold current channel membership through the runtime mutation; leave/revoke
    // uses the same ordering (membership first, then media) to prevent resurrection.
    let channels = state.channels.read().await;
    let channel = channels
        .get(&req.channel_id)
        .ok_or_else(|| anyhow::anyhow!("voice channel unavailable"))?;
    if !channel.members.contains(sender) {
        bail!("voice membership revoked");
    }
    state
        .media
        .apply(sender, &session.user_id, &req, &channel.members)
        .await
}

/// Delivery-time membership check prevents queued SDP/ICE escaping after a leave.
pub async fn may_deliver(state: &State, recipient: &str, payload: &[u8]) -> bool {
    let Ok(event) = MediaEvent::decode(payload) else {
        return false;
    };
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
