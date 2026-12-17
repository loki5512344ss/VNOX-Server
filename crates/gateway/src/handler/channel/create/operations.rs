use super::{Result, State, channels, info, session};
use crate::{handler::chat::wire, net::outbound::ServerMessage, proto::v5};

/// Handle a DeleteChannel request — remove the channel from the store and
/// broadcast the deletion to all sessions.
pub async fn handle_channel_delete(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::DeleteChannel,
    state: &State,
) -> Result<()> {
    let sess = match session::get(&state.sessions, session_id).await {
        Some(s) => s,
        None => return Ok(()),
    };

    if req.channel_id == "general" || req.channel_id == "voice" {
        return outbound
            .send(wire::error(
                v5::ErrorCode::Forbidden,
                "cannot delete default channels",
            ))
            .await;
    }

    let access = state.access.write().await;
    let channel = channels::get_channel(&state.channels, &req.channel_id).await;
    if !super::super::may_manage_session(
        state,
        &sess,
        channel.as_ref().and_then(|c| c.guild_id.as_deref()),
    )
    .await?
    {
        drop(access);
        return super::super::denied(outbound).await;
    }
    if channel
        .as_ref()
        .is_some_and(|channel| channel.kind == channels::ChannelKind::Forum)
        && state.storage.forum_has_topics(&req.channel_id).await?
    {
        drop(access);
        return outbound
            .send(wire::error(
                v5::ErrorCode::Forbidden,
                "forum contains topics; deletion is disabled to preserve its posts",
            ))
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
    super::super::revoke_channel(state, &req.channel_id).await;
    let existed = channels::delete(&state.channels, &req.channel_id).await;
    for child in children {
        channels::set_layout(&state.channels, &child.id, None, child.position).await;
        super::super::notify_scope_locked(
            state,
            child.guild_id.as_deref(),
            None,
            ServerMessage::ChannelEditedEvent(v5::ChannelEditedEvent {
                channel_id: child.id,
                channel_name: child.name,
                parent_id: Some(String::new()),
                position: Some(child.position),
            }),
        )
        .await?;
    }

    if existed
        && channel
            .as_ref()
            .is_some_and(|channel| channel.guild_id.is_none())
    {
        super::super::notify_global(
            state,
            None,
            ServerMessage::ChannelDeletedEvent(v5::ChannelDeletedEvent {
                channel_id: req.channel_id.clone(),
            }),
        );
    }
    drop(access);

    if !existed {
        return outbound
            .send(wire::error(v5::ErrorCode::NotFound, "channel not found"))
            .await;
    }

    info!(
        "channel_delete: '{}' removed by {}",
        req.channel_id, sess.nickname
    );

    if channel
        .as_ref()
        .is_some_and(|channel| channel.guild_id.is_some())
    {
        super::super::notify_guild(
            state,
            channel
                .as_ref()
                .and_then(|channel| channel.guild_id.as_deref()),
            None,
            ServerMessage::ChannelDeletedEvent(v5::ChannelDeletedEvent {
                channel_id: req.channel_id.clone(),
            }),
        )
        .await?;
    }
    outbound
        .send(ServerMessage::DeleteChannelResult(
            v5::DeleteChannelResult {},
        ))
        .await
}

/// Handle a ListChannels request — reply with known channels, optionally filtered by guild_id.
pub async fn handle_channel_list(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::ListChannels,
    state: &State,
) -> Result<()> {
    let Some(sess) = session::get(&state.sessions, session_id).await else {
        return Ok(());
    };
    let guilds = state.storage.list_user_guilds(&sess.user_id).await?;
    let filter_guild_id = req.guild_id;

    let mut channels = channels::list(&state.channels).await;
    channels.sort_by(|a, b| a.position.cmp(&b.position).then_with(|| a.id.cmp(&b.id)));
    let items: Vec<v5::ChannelListItem> = channels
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
        .filter(|c| super::super::visible_kind(&c.kind, &sess))
        .map(|c| v5::ChannelListItem {
            channel_id: c.id.clone(),
            channel_name: c.name.clone(),
            kind: wire::channel_kind_to_v5(&c.kind),
            guild_id: c.guild_id.clone(),
            parent_id: c.parent_id.clone(),
            position: c.position,
        })
        .collect();
    outbound
        .send(ServerMessage::ListChannelsResult(v5::ListChannelsResult {
            channels: items,
            guild_id: None,
        }))
        .await
}
