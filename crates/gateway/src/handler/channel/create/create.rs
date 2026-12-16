use anyhow::Result;
use tracing::{info, warn};

use crate::{
    domain::{channels, session},
    handler::chat::wire,
    net::state::State,
    proto::v5,
};

/// Handle a CreateChannel request — register a new channel in the store and
/// broadcast the new channel metadata to all sessions so their sidebars update.
pub async fn handle_channel_create(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::CreateChannel,
    state: &State,
) -> Result<()> {
    let sess = match session::get(&state.sessions, session_id).await {
        Some(s) => s,
        None => return Ok(()),
    };

    let Some(kind) = wire::channel_kind_from_v5(req.kind) else {
        warn!(
            "channel_create from {}: invalid kind '{}'",
            sess.nickname, req.kind
        );
        return outbound
            .send(wire::error(
                v5::ErrorCode::InvalidRequest,
                "invalid channel kind",
            ))
            .await;
    };

    if !super::visible_kind(&kind, &sess) {
        return outbound
            .send(wire::error(
                v5::ErrorCode::CapabilityRequired,
                "channel kind capability was not negotiated",
            ))
            .await;
    }
    let parent_id = req
        .parent_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let channel_id = req.channel_id.trim().to_string();
    let channel_name = if req.channel_name.trim().is_empty() {
        channel_id.clone()
    } else {
        req.channel_name.trim().to_string()
    };

    if channel_id.is_empty()
        || channel_id.len() > 128
        || channel_name.chars().count() > 100
        || channel_id.chars().any(char::is_control)
        || channel_name.chars().any(char::is_control)
    {
        return outbound
            .send(wire::error(
                v5::ErrorCode::InvalidRequest,
                "channel_id is required",
            ))
            .await;
    }

    if !state.rate_limiter.try_consume(session_id) {
        state.metrics.inc(&state.metrics.rate_limited_events);
        warn!("rate-limited channel_create from {}", sess.nickname);
        return outbound
            .send(wire::error_with_retry(
                v5::ErrorCode::RateLimited,
                "slow down — too many channel operations",
                1000,
            ))
            .await;
    }

    let access = state.access.write().await;
    if !super::may_manage_session(state, &sess, req.guild_id.as_deref()).await? {
        drop(access);
        return super::denied(outbound).await;
    }

    let guild_id = req.guild_id.clone();
    if let Err(message) = super::layout::validate(
        state,
        &channel_id,
        &kind,
        guild_id.as_deref(),
        parent_id.as_deref(),
        req.position,
    )
    .await
    {
        drop(access);
        return outbound
            .send(wire::error(v5::ErrorCode::InvalidRequest, message))
            .await;
    }

    let created = if channels::get_channel(&state.channels, &channel_id)
        .await
        .is_some()
    {
        false
    } else {
        state
            .storage
            .create_channel_with_layout(
                &channel_id,
                &channel_name,
                kind.as_str(),
                guild_id.as_deref(),
                parent_id.as_deref(),
                req.position,
            )
            .await?
    };
    if created {
        channels::create(
            &state.channels,
            &channel_id,
            &channel_name,
            kind.clone(),
            guild_id.clone(),
        )
        .await;
        channels::set_layout(
            &state.channels,
            &channel_id,
            parent_id.clone(),
            req.position,
        )
        .await;
    }
    if created && guild_id.is_none() {
        super::notify_global(
            state,
            Some(session_id),
            crate::net::outbound::ServerMessage::ChannelCreatedEvent(v5::ChannelCreatedEvent {
                channel_id: channel_id.clone(),
                channel_name: channel_name.clone(),
                kind: wire::channel_kind_to_v5(&kind),
                guild_id: None,
                parent_id: parent_id.clone(),
                position: req.position,
            }),
        );
    }
    drop(access);
    if !created {
        return outbound
            .send(wire::error(
                v5::ErrorCode::Conflict,
                "channel already exists",
            ))
            .await;
    }

    info!(
        "channel_create: {} created '{}' ({}) by {}",
        channel_id,
        channel_name,
        kind.as_str(),
        sess.nickname
    );

    let snapshot = v5::ChannelState {
        channel_id: channel_id.clone(),
        channel_name: channel_name.clone(),
        kind: wire::channel_kind_to_v5(&kind),
        members: Vec::new(),
        voice_endpoint: state.config.voice.bind.clone(),
        guild_id: req.guild_id.clone(),
        parent_id: parent_id.clone(),
        position: req.position,
    };
    outbound
        .send(crate::net::outbound::ServerMessage::CreateChannelResult(
            v5::CreateChannelResult {
                channel: Some(snapshot),
            },
        ))
        .await?;

    if guild_id.is_some() {
        super::notify_guild(
            state,
            guild_id.as_deref(),
            Some(session_id),
            crate::net::outbound::ServerMessage::ChannelCreatedEvent(v5::ChannelCreatedEvent {
                channel_id,
                channel_name,
                kind: wire::channel_kind_to_v5(&kind),
                guild_id: guild_id.clone(),
                parent_id,
                position: req.position,
            }),
        )
        .await?;
    }

    Ok(())
}

#[path = "operations.rs"]
mod operations;
pub use operations::{handle_channel_delete, handle_channel_list};
