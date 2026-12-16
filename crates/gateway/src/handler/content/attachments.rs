use crate::{
    handler::Ctx,
    net::state::BroadcastMsg,
    proto::v5::{
        self, ErrorCode, FetchAttachment, FetchAttachmentResult, UploadAttachment,
        UploadAttachmentResult,
    },
};
use anyhow::{Result, bail};
use image::{AnimationDecoder, ImageDecoder};
use std::io::Cursor;

const MAX_BYTES: usize = 3 * 1024 * 1024;

pub enum Request {
    Upload(UploadAttachment),
    Fetch(FetchAttachment),
}

struct ApiError {
    code: ErrorCode,
    message: String,
}

impl ApiError {
    fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(error: anyhow::Error) -> Self {
        Self::new(ErrorCode::Internal, error.to_string())
    }
}

impl From<tokio::task::JoinError> for ApiError {
    fn from(error: tokio::task::JoinError) -> Self {
        Self::new(ErrorCode::Internal, error.to_string())
    }
}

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

pub async fn handle<S: crate::net::outbound::MessageSink>(
    ctx: &mut Ctx<'_, S>,
    session_id: &str,
    request: Request,
) -> Result<()> {
    let outcome: std::result::Result<ServerResult, ApiError> = async {
        let (channel_id, data, attachment_id) = match request {
            Request::Upload(request) => {
                if request.channel_id.is_empty() || request.channel_id.len() > 128 {
                    return Err(ApiError::new(
                        ErrorCode::InvalidRequest,
                        "invalid attachment request",
                    ));
                }
                (request.channel_id, Some(request.data), String::new())
            }
            Request::Fetch(request) => {
                if request.channel_id.is_empty()
                    || request.channel_id.len() > 128
                    || request.attachment_id.is_empty()
                    || request.attachment_id.len() > 128
                {
                    return Err(ApiError::new(
                        ErrorCode::InvalidRequest,
                        "invalid attachment request",
                    ));
                }
                (request.channel_id, None, request.attachment_id)
            }
        };
        let _access = ctx.state.access.read().await;
        let session = crate::domain::session::get(&ctx.state.sessions, session_id)
            .await
            .ok_or_else(|| ApiError::new(ErrorCode::AuthFailed, "session expired"))?;
        if session.channel_id.as_deref() != Some(channel_id.as_str()) {
            return Err(ApiError::new(
                ErrorCode::Forbidden,
                "join this channel before accessing attachments",
            ));
        }
        let channel = crate::domain::channels::get_channel(&ctx.state.channels, &channel_id)
            .await
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "channel not found"))?;
        if channel.kind != crate::domain::channels::ChannelKind::Text {
            return Err(ApiError::new(
                ErrorCode::Forbidden,
                "image attachments require a text channel",
            ));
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
                return Err(ApiError::new(
                    ErrorCode::Forbidden,
                    "guild membership required",
                ));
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
                    return Err(ApiError::new(
                        ErrorCode::Forbidden,
                        "MESSAGE_SEND permission required",
                    ));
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
            return Err(ApiError::new(
                ErrorCode::RateLimited,
                "image request rate limit reached",
            ));
        }
        if let Some(data) = data {
            if data.len() > MAX_BYTES {
                return Err(ApiError::new(
                    ErrorCode::PayloadTooLarge,
                    "image exceeds 3 MiB",
                ));
            }
            static VALIDATIONS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
            let _permit = VALIDATIONS.try_acquire().map_err(|_| {
                ApiError::new(
                    ErrorCode::Unavailable,
                    "image validation is busy; try again",
                )
            })?;
            let (data, mime) = tokio::task::spawn_blocking(move || -> Result<_> {
                let mime = validate(&data)?;
                Ok((data, mime))
            })
            .await?
            .map_err(|error| ApiError::new(ErrorCode::InvalidRequest, error.to_string()))?;
            let id = uuid::Uuid::new_v4().to_string();
            let msg = crate::proto::ChatMessage {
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
                return Err(ApiError::new(
                    ErrorCode::Internal,
                    "could not save image message",
                ));
            }
            let _ = ctx.state.broadcast.send(BroadcastMsg {
                channel_id: Some(channel_id.clone()),
                exclude_session: None,
                target_session_id: None,
                data: crate::net::outbound::ServerMessage::ChatMessage((msg).clone()),
            });
            Ok(ServerResult::Upload(UploadAttachmentResult {
                channel_id,
                attachment_id: id,
                mime: mime.into(),
            }))
        } else {
            let (mime, data) = ctx
                .state
                .storage
                .get_attachment(&attachment_id, &channel_id)
                .await?
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "image not found"))?;
            Ok(ServerResult::Fetch(FetchAttachmentResult {
                channel_id,
                attachment_id,
                mime,
                data,
            }))
        }
    }
    .await;
    match outcome {
        Ok(ServerResult::Upload(result)) => {
            ctx.outbound
                .send(crate::net::outbound::ServerMessage::UploadAttachmentResult(
                    result,
                ))
                .await
        }
        Ok(ServerResult::Fetch(result)) => {
            ctx.outbound
                .send(crate::net::outbound::ServerMessage::FetchAttachmentResult(
                    result,
                ))
                .await
        }
        Err(error) => {
            tracing::debug!(%error.message, "attachment request rejected");
            ctx.outbound
                .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
                    code: error.code as i32,
                    message: error.message.chars().take(256).collect(),
                    retry_after_ms: 0,
                    protocol_min: 0,
                    protocol_max: 0,
                }))
                .await
        }
    }
}

enum ServerResult {
    Upload(UploadAttachmentResult),
    Fetch(FetchAttachmentResult),
}

#[cfg(test)]
#[path = "../../../tests/unit/handler/handler_content_attachments.rs"]
mod tests;
