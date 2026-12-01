use crate::{
    handler::Ctx,
    net::{io, state::BroadcastMsg},
    proto::{self, PacketId},
};
use anyhow::{Result, bail};
use image::{AnimationDecoder, ImageDecoder};
use prost::Message;
use std::io::Cursor;
use tokio::io::{AsyncRead, AsyncWrite};

const MAX_BYTES: usize = 3 * 1024 * 1024;

fn validate(data: &[u8]) -> Result<&'static str> {
    if data.is_empty() || data.len() > MAX_BYTES {
        bail!("image must be between 1 byte and 3 MiB");
    }
    let format = image::guess_format(data)?;
    let mime = match format {
        image::ImageFormat::Png => "image/png",
        image::ImageFormat::Jpeg => "image/jpeg",
        image::ImageFormat::Gif => "image/gif",
        _ => bail!("only PNG, JPEG and GIF are supported"),
    };
    let mut reader = image::ImageReader::with_format(Cursor::new(data), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits.clone());
    let (w, h) = image::ImageReader::with_format(Cursor::new(data), format).into_dimensions()?;
    if w == 0 || h == 0 || w > 4096 || h > 4096 || u64::from(w) * u64::from(h) > 4_000_000 {
        bail!("image dimensions exceed limits");
    }
    if format == image::ImageFormat::Gif {
        let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(data))?;
        decoder.set_limits(limits)?;
        let mut frames = 0;
        let mut pixels = 0u64;
        for frame in decoder.into_frames() {
            let frame = frame?;
            frames += 1;
            pixels += u64::from(frame.buffer().width()) * u64::from(frame.buffer().height());
            if frames > 120 || pixels > 8_388_608 {
                bail!("GIF animation exceeds limits");
            }
        }
        if frames == 0 {
            bail!("GIF has no frames");
        }
    } else {
        reader.decode()?;
    }
    Ok(mime)
}

pub async fn handle<S: AsyncRead + AsyncWrite + Unpin>(
    ctx: &mut Ctx<'_, S>,
    session_id: &str,
    pid: PacketId,
    payload: &[u8],
) -> Result<()> {
    let (request_id, channel_id, data, attachment_id) = if pid == PacketId::AttachmentUpload {
        let p = proto::AttachmentUpload::decode(payload)?;
        (p.request_id, p.channel_id, Some(p.data), String::new())
    } else {
        let p = proto::AttachmentFetch::decode(payload)?;
        (p.request_id, p.channel_id, None, p.attachment_id)
    };
    let mut response = proto::AttachmentResult {
        request_id,
        channel_id: channel_id.clone(),
        attachment_id,
        ..Default::default()
    };
    let result: Result<()> = async {
        if response.request_id.len() > 128
            || channel_id.len() > 128
            || response.attachment_id.len() > 128
        {
            bail!("invalid attachment request");
        }
        let _access = ctx.state.access.read().await;
        let session = crate::domain::session::get(&ctx.state.sessions, session_id)
            .await
            .ok_or_else(|| anyhow::anyhow!("session expired"))?;
        if session.channel_id.as_deref() != Some(channel_id.as_str()) {
            bail!("join this channel before accessing attachments");
        }
        let channel = crate::domain::channels::get_channel(&ctx.state.channels, &channel_id)
            .await
            .ok_or_else(|| anyhow::anyhow!("channel not found"))?;
        if channel.kind != crate::domain::channels::ChannelKind::Text {
            bail!("image attachments require a text channel");
        }
        if let Some(guild_id) = &channel.guild_id {
            if !ctx
                .state
                .storage
                .list_user_guilds(&session.user_id)
                .await?
                .iter()
                .any(|guild| &guild.id == guild_id)
            {
                bail!("guild membership required");
            }
            if data.is_some() {
                let owner = ctx
                    .state
                    .storage
                    .get_guild(guild_id)
                    .await?
                    .is_some_and(|guild| guild.owner_id == session.user_id);
                let roles = ctx
                    .state
                    .storage
                    .get_user_role_perms(guild_id, &session.user_id)
                    .await?;
                let permissions = crate::domain::permissions::Permissions::from_role_perms(&roles);
                if !owner && !permissions.has(crate::domain::permissions::Permissions::MESSAGE_SEND)
                {
                    bail!("MESSAGE_SEND permission required");
                }
            }
        }
        let allowed = if data.is_some() {
            ctx.state.rate_limiter.try_consume(session_id)
        } else {
            ctx.state
                .rate_limiter
                .try_consume_attachment_fetch(session_id)
        };
        if !allowed {
            bail!("image request rate limit reached");
        }
        if let Some(data) = data {
            if data.len() > MAX_BYTES {
                bail!("image exceeds 3 MiB");
            }
            static VALIDATIONS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
            let _permit = VALIDATIONS
                .try_acquire()
                .map_err(|_| anyhow::anyhow!("image validation is busy; try again"))?;
            let (data, mime) = tokio::task::spawn_blocking(move || -> Result<_> {
                let mime = validate(&data)?;
                Ok((data, mime))
            })
            .await??;
            let id = uuid::Uuid::new_v4().to_string();
            let msg = proto::ChatMessage {
                message_id: uuid::Uuid::new_v4().to_string(),
                channel_id: channel_id.clone(),
                sender_id: session.user_id,
                content: format!("vnox-attachment:{id}"),
                timestamp: crate::domain::storage::now_ms(),
                edited: false,
                reply_to: None,
            };
            if !ctx
                .state
                .storage
                .save_attachment_message(&msg, &id, mime, &data)
                .await?
            {
                bail!("could not save image message");
            }
            let _ = ctx.state.broadcast.send(BroadcastMsg {
                channel_id: Some(channel_id.clone()),
                exclude_session: None,
                target_session_id: None,
                data: proto::encode_packet(PacketId::ChatMessage, 0, &proto::to_payload(&msg)),
            });
            response.attachment_id = id;
            response.mime = mime.into();
        } else {
            let (mime, data) = ctx
                .state
                .storage
                .get_attachment(&response.attachment_id, &channel_id)
                .await?
                .ok_or_else(|| anyhow::anyhow!("image not found"))?;
            response.mime = mime;
            response.data = data;
        }
        Ok(())
    }
    .await;
    if let Err(error) = result {
        tracing::debug!(%error, "attachment request rejected");
        response.error = error.to_string().chars().take(256).collect();
    }
    response.request_id = response.request_id.chars().take(128).collect();
    response.channel_id = response.channel_id.chars().take(128).collect();
    response.attachment_id = response.attachment_id.chars().take(128).collect();
    io::send_frame(
        ctx.stream,
        PacketId::AttachmentResult,
        ctx.seq,
        &proto::to_payload(&response),
    )
    .await?;
    Ok(())
}
#[cfg(test)]
mod tests {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/unit/handler_content_attachments.rs"
    ));
}
