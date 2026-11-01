use anyhow::Result;
use prost::Message;
use tokio::io::{AsyncRead, AsyncWrite};
use tracing::info;

use crate::{
    domain::{channels, session},
    net::{io, state::State},
    proto::{ChannelEditPayload, PacketId, encode_packet, to_payload},
};

pub async fn handle_channel_edit(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    seq: &mut u32,
    session_id: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    let req = ChannelEditPayload::decode(payload)?;
    let sess = match session::get(&state.sessions, session_id).await {
        Some(s) => s,
        None => return Ok(()),
    };

    let channel_id = req.channel_id.trim().to_string();
    let channel_name = req.channel_name.trim().to_string();

    if channel_id.is_empty()
        || channel_name.is_empty()
        || channel_id.len() > 128
        || channel_name.chars().count() > 100
        || channel_name.chars().any(char::is_control)
    {
        io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&crate::proto::ErrorPayload {
                code: crate::proto::ErrorCode::InvalidPacket as u32,
                message: "channel_id and channel_name are required".into(),
            }),
        )
        .await?;
        return Ok(());
    }

    let access = state.access.write().await;
    let channel = channels::get_channel(&state.channels, &channel_id).await;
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
    let Some(existing) = channel.as_ref() else {
        drop(access);
        return io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&crate::proto::ErrorPayload {
                code: crate::proto::ErrorCode::ChannelNotFound as u32,
                message: "channel not found".into(),
            }),
        )
        .await;
    };
    let parent_id = match req.parent_id.as_deref() {
        Some(parent) => {
            let parent = parent.trim();
            if parent.is_empty() {
                None
            } else {
                Some(parent.to_owned())
            }
        }
        None => existing.parent_id.clone(),
    };
    let position = req.position.unwrap_or(existing.position);
    if !super::visible_kind(&existing.kind, &sess) {
        drop(access);
        return super::denied(stream, seq).await;
    }
    if let Err(message) = super::layout::validate(
        state,
        &channel_id,
        &existing.kind,
        existing.guild_id.as_deref(),
        parent_id.as_deref(),
        position,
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
    if !state
        .storage
        .update_channel_with_layout(&channel_id, &channel_name, parent_id.as_deref(), position)
        .await?
    {
        drop(access);
        return io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&crate::proto::ErrorPayload {
                code: crate::proto::ErrorCode::ChannelNotFound as u32,
                message: "channel not found".into(),
            }),
        )
        .await;
    }
    channels::set_layout(&state.channels, &channel_id, parent_id.clone(), position).await;
    let renamed = channels::rename(&state.channels, &channel_id, &channel_name).await;

    if renamed
        && channel
            .as_ref()
            .is_some_and(|channel| channel.guild_id.is_none())
    {
        super::notify_global(
            state,
            None,
            encode_packet(
                PacketId::ChannelEdit,
                0,
                &to_payload(&ChannelEditPayload {
                    channel_id: channel_id.clone(),
                    channel_name: channel_name.clone(),
                    parent_id: Some(parent_id.clone().unwrap_or_default()),
                    position: Some(position),
                }),
            ),
        );
    }
    drop(access);
    if !renamed {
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
        "channel_edit: '{}' renamed to '{}' by {}",
        channel_id, channel_name, sess.nickname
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
                PacketId::ChannelEdit,
                0,
                &to_payload(&ChannelEditPayload {
                    channel_id: channel_id.clone(),
                    channel_name: channel_name.clone(),
                    parent_id: Some(parent_id.clone().unwrap_or_default()),
                    position: Some(position),
                }),
            ),
        )
        .await?;
    }

    Ok(())
}
