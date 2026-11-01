use anyhow::Result;
use prost::Message;
use tokio::io::{AsyncRead, AsyncWrite};
use tracing::{info, warn};

use crate::{
    domain::{channels, session},
    net::{io, state::State},
    proto::{
        ChannelCreatePayload, ChannelDeletePayload, ChannelListItem, ChannelListPayload,
        ChannelStatePayload, PacketId, encode_packet, to_payload,
    },
};

/// Handle a ChannelCreate request — register a new channel in the store and
/// broadcast the new ChannelState to all sessions so their sidebars update.
pub async fn handle_channel_create(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    seq: &mut u32,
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
            io::send_frame(
                stream,
                PacketId::Error,
                seq,
                &to_payload(&crate::proto::ErrorPayload {
                    code: crate::proto::ErrorCode::InvalidPacket as u32,
                    message: format!("invalid channel kind: {other}"),
                }),
            )
            .await?;
            return Ok(());
        }
    };

    if !super::visible_kind(&kind, &sess) {
        return io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&crate::proto::ErrorPayload {
                code: crate::proto::ErrorCode::InvalidPacket as u32,
                message: "channel kind capability was not negotiated".into(),
            }),
        )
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
        io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&crate::proto::ErrorPayload {
                code: crate::proto::ErrorCode::InvalidPacket as u32,
                message: "channel_id is required".into(),
            }),
        )
        .await?;
        return Ok(());
    }

    // Limit channel-create rate (reuse the per-session token bucket — 1 token
    // means 1 channel-create per rate window).
    if !state.rate_limiter.try_consume(session_id) {
        state.metrics.inc(&state.metrics.rate_limited_events);
        warn!("rate-limited channel_create from {}", sess.nickname);
        io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&crate::proto::ErrorPayload {
                code: crate::proto::ErrorCode::RateLimited as u32,
                message: "slow down — too many channel operations".into(),
            }),
        )
        .await?;
        return Ok(());
    }

    let access = state.access.write().await;
    if !super::may_manage_session(state, &sess, req.guild_id.as_deref()).await? {
        drop(access);
        super::denied(stream, seq).await?;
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
        return io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&crate::proto::ErrorPayload {
                code: crate::proto::ErrorCode::InvalidPacket as u32,
                message: message.into(),
            }),
        )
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
            encode_packet(
                PacketId::ChannelCreate,
                0,
                &to_payload(&ChannelCreatePayload {
                    channel_id: channel_id.clone(),
                    channel_name: channel_name.clone(),
                    kind: kind.as_str().into(),
                    guild_id: None,
                    parent_id: parent_id.clone(),
                    position: req.position,
                }),
            ),
        );
    }
    drop(access);
    if !created {
        io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&crate::proto::ErrorPayload {
                code: crate::proto::ErrorCode::ChannelNotFound as u32,
                message: "channel already exists".into(),
            }),
        )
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
    io::send_frame(stream, PacketId::ChannelState, seq, &to_payload(&sp)).await?;

    if guild_id.is_some() {
        super::notify_guild(
            state,
            guild_id.as_deref(),
            Some(session_id),
            encode_packet(
                PacketId::ChannelCreate,
                0,
                &to_payload(&ChannelCreatePayload {
                    channel_id: channel_id.clone(),
                    channel_name: channel_name.clone(),
                    kind: kind.as_str().into(),
                    guild_id: guild_id.clone(),
                    parent_id: parent_id.clone(),
                    position: req.position,
                }),
            ),
        )
        .await?;
    }

    Ok(())
}

/// Handle a ChannelDelete request — remove the channel from the store and
/// broadcast the deletion to all sessions.
pub async fn handle_channel_delete(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    seq: &mut u32,
    session_id: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    let req = ChannelDeletePayload::decode(payload)?;
    let sess = match session::get(&state.sessions, session_id).await {
        Some(s) => s,
        None => return Ok(()),
    };

    // Protect default channels from deletion.
    if req.channel_id == "general" || req.channel_id == "voice" {
        io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&crate::proto::ErrorPayload {
                code: crate::proto::ErrorCode::PermissionDenied as u32,
                message: "cannot delete default channels".into(),
            }),
        )
        .await?;
        return Ok(());
    }

    let access = state.access.write().await;
    let channel = channels::get_channel(&state.channels, &req.channel_id).await;
    if !super::may_manage_session(
        state,
        &sess,
        channel.as_ref().and_then(|c| c.guild_id.as_deref()),
    )
    .await?
    {
        drop(access);
        super::denied(stream, seq).await?;
        return Ok(());
    }
    if channel
        .as_ref()
        .is_some_and(|channel| channel.kind == channels::ChannelKind::Forum)
        && state.storage.forum_has_topics(&req.channel_id).await?
    {
        drop(access);
        return io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&crate::proto::ErrorPayload {
                code: crate::proto::ErrorCode::PermissionDenied as u32,
                message: "forum contains topics; deletion is disabled to preserve its posts".into(),
            }),
        )
        .await;
    }
    let children = if channel
        .as_ref()
        .is_some_and(|channel| channel.kind == channels::ChannelKind::Category)
    {
        channels::list(&state.channels)
            .await
            .into_iter()
            .filter(|child| child.parent_id.as_deref() == Some(req.channel_id.as_str()))
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    state.storage.delete_channel(&req.channel_id).await?;
    super::revoke_channel(state, &req.channel_id).await;
    let existed = channels::delete(&state.channels, &req.channel_id).await;
    for child in children {
        channels::set_layout(&state.channels, &child.id, None, child.position).await;
        super::notify_scope_locked(
            state,
            child.guild_id.as_deref(),
            None,
            encode_packet(
                PacketId::ChannelEdit,
                0,
                &to_payload(&crate::proto::ChannelEdit {
                    channel_id: child.id,
                    channel_name: child.name,
                    parent_id: Some(String::new()),
                    position: Some(child.position),
                }),
            ),
        )
        .await?;
    }

    if existed
        && channel
            .as_ref()
            .is_some_and(|channel| channel.guild_id.is_none())
    {
        super::notify_global(
            state,
            None,
            encode_packet(
                PacketId::ChannelDelete,
                0,
                &to_payload(&ChannelDeletePayload {
                    channel_id: req.channel_id.clone(),
                }),
            ),
        );
    }
    drop(access);

    if !existed {
        io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&crate::proto::ErrorPayload {
                code: crate::proto::ErrorCode::ChannelNotFound as u32,
                message: "channel not found".into(),
            }),
        )
        .await?;
        return Ok(());
    }

    info!(
        "channel_delete: '{}' removed by {}",
        req.channel_id, sess.nickname
    );

    if channel
        .as_ref()
        .is_some_and(|channel| channel.guild_id.is_some())
    {
        super::notify_guild(
            state,
            channel
                .as_ref()
                .and_then(|channel| channel.guild_id.as_deref()),
            None,
            encode_packet(
                PacketId::ChannelDelete,
                0,
                &to_payload(&ChannelDeletePayload {
                    channel_id: req.channel_id.clone(),
                }),
            ),
        )
        .await?;
    }

    Ok(())
}

/// Handle a ChannelList request — reply with known channels, optionally filtered by guild_id.
pub async fn handle_channel_list(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    seq: &mut u32,
    session_id: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    let Some(sess) = session::get(&state.sessions, session_id).await else {
        return Ok(());
    };
    let guilds = state.storage.list_user_guilds(&sess.user_id).await?;

    // Decode optional guild_id filter from request.
    let filter_guild_id = if !payload.is_empty() {
        let req = ChannelListPayload::decode(payload).ok();
        req.and_then(|r| r.guild_id)
    } else {
        None
    };

    let mut channels = channels::list(&state.channels).await;
    channels.sort_by(|a, b| a.position.cmp(&b.position).then_with(|| a.id.cmp(&b.id)));
    let items: Vec<ChannelListItem> = channels
        .iter()
        .filter(|c| {
            c.guild_id
                .as_ref()
                .is_none_or(|guild| guilds.iter().any(|g| &g.id == guild))
        })
        .filter(|c| {
            filter_guild_id
                .as_ref()
                .map(|gid| c.guild_id.as_deref() == Some(gid.as_str()))
                .unwrap_or(true)
        })
        .filter(|c| super::visible_kind(&c.kind, &sess))
        .map(|c| ChannelListItem {
            channel_id: c.id.clone(),
            channel_name: c.name.clone(),
            kind: c.kind.as_str().into(),
            guild_id: c.guild_id.clone(),
            parent_id: c.parent_id.clone(),
            position: c.position,
        })
        .collect();
    let p = ChannelListPayload {
        channels: items,
        guild_id: None,
    };
    io::send_frame(stream, PacketId::ChannelList, seq, &to_payload(&p)).await?;
    Ok(())
}
