use anyhow::Result;
use prost::Message;
use tracing::{info, warn};

use crate::{
    domain::{channels, session},
    net::state::State,
    proto::{
        ChannelCreatePayload, ChannelDeletePayload, ChannelListItem, ChannelListPayload,
        ChannelStatePayload,
    },
};

/// Handle a ChannelCreate request — register a new channel in the store and
/// broadcast the new ChannelState to all sessions so their sidebars update.
pub async fn handle_channel_create(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    let req = ChannelCreatePayload::decode(payload)?;
    let sess = match session::get(&state.sessions, session_id).await {
        Some(s) => s,
        None => return Ok(()),
    };

    // Validate kind.
    let kind = match req.kind.as_str() {
        "text" => channels::ChannelKind::Text,
        "voice" => channels::ChannelKind::Voice,
        "category" => channels::ChannelKind::Category,
        "forum" => channels::ChannelKind::Forum,
        other => {
            warn!(
                "channel_create from {}: invalid kind '{other}'",
                sess.nickname
            );
            outbound
                .send(crate::net::outbound::ServerMessage::Error(
                    crate::proto::ErrorPayload {
                        code: crate::proto::ErrorCode::InvalidPacket as u32,
                        message: format!("invalid channel kind: {other}"),
                    },
                ))
                .await?;
            return Ok(());
        }
    };

    if !super::visible_kind(&kind, &sess) {
        return outbound
            .send(crate::net::outbound::ServerMessage::Error(
                crate::proto::ErrorPayload {
                    code: crate::proto::ErrorCode::InvalidPacket as u32,
                    message: "channel kind capability was not negotiated".into(),
                },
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
        outbound
            .send(crate::net::outbound::ServerMessage::Error(
                crate::proto::ErrorPayload {
                    code: crate::proto::ErrorCode::InvalidPacket as u32,
                    message: "channel_id is required".into(),
                },
            ))
            .await?;
        return Ok(());
    }

    // Limit channel-create rate (reuse the per-session token bucket — 1 token
    // means 1 channel-create per rate window).
    if !state.rate_limiter.try_consume(session_id) {
        state.metrics.inc(&state.metrics.rate_limited_events);
        warn!("rate-limited channel_create from {}", sess.nickname);
        outbound
            .send(crate::net::outbound::ServerMessage::Error(
                crate::proto::ErrorPayload {
                    code: crate::proto::ErrorCode::RateLimited as u32,
                    message: "slow down — too many channel operations".into(),
                },
            ))
            .await?;
        return Ok(());
    }

    let access = state.access.write().await;
    if !super::may_manage_session(state, &sess, req.guild_id.as_deref()).await? {
        drop(access);
        super::denied(outbound).await?;
        return Ok(());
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
            .send(crate::net::outbound::ServerMessage::Error(
                crate::proto::ErrorPayload {
                    code: crate::proto::ErrorCode::InvalidPacket as u32,
                    message: message.into(),
                },
            ))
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
            crate::net::outbound::ServerMessage::ChannelCreate(ChannelCreatePayload {
                channel_id: channel_id.clone(),
                channel_name: channel_name.clone(),
                kind: kind.as_str().into(),
                guild_id: None,
                parent_id: parent_id.clone(),
                position: req.position,
            }),
        );
    }
    drop(access);
    if !created {
        outbound
            .send(crate::net::outbound::ServerMessage::Error(
                crate::proto::ErrorPayload {
                    code: crate::proto::ErrorCode::ChannelNotFound as u32,
                    message: "channel already exists".into(),
                },
            ))
            .await?;
        return Ok(());
    }

    info!(
        "channel_create: {} created '{}' ({}) by {}",
        channel_id,
        channel_name,
        kind.as_str(),
        sess.nickname
    );

    // Reply to creator with ChannelState (no members yet).
    let sp = ChannelStatePayload {
        channel_id: channel_id.clone(),
        channel_name: channel_name.clone(),
        kind: kind.as_str().into(),
        members: Vec::new(),
        voice_endpoint: state.config.voice.bind.clone(),
        guild_id: req.guild_id.clone(),
        parent_id: parent_id.clone(),
        position: req.position,
    };
    outbound
        .send(crate::net::outbound::ServerMessage::ChannelState(
            (sp).clone(),
        ))
        .await?;

    if guild_id.is_some() {
        super::notify_guild(
            state,
            guild_id.as_deref(),
            Some(session_id),
            crate::net::outbound::ServerMessage::ChannelCreate(ChannelCreatePayload {
                channel_id: channel_id.clone(),
                channel_name: channel_name.clone(),
                kind: kind.as_str().into(),
                guild_id: guild_id.clone(),
                parent_id: parent_id.clone(),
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
