use super::{
    AsyncRead, AsyncWrite, ChannelDeletePayload, ChannelListItem, ChannelListPayload, Message,
    PacketId, Result, State, channels, encode_packet, info, io, session, to_payload,
};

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
    if !super::super::may_manage_session(
        state,
        &sess,
        channel.as_ref().and_then(|c| c.guild_id.as_deref()),
    )
    .await?
    {
        drop(access);
        super::super::denied(stream, seq).await?;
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
    super::super::revoke_channel(state, &req.channel_id).await;
    let existed = channels::delete(&state.channels, &req.channel_id).await;
    for child in children {
        channels::set_layout(&state.channels, &child.id, None, child.position).await;
        super::super::notify_scope_locked(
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
        super::super::notify_global(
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
        super::super::notify_guild(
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
        .filter(|c| super::super::visible_kind(&c.kind, &sess))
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
