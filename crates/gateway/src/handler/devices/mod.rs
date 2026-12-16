//! Bounded, session-authorized device, delivery and blob commands on LNEx v5.
use anyhow::Result;
use prost::Message;

use crate::{
    domain::{
        session,
        storage::phase1::{Phase1Actor, StorageError},
    },
    handler::Ctx,
    net::outbound::ServerMessage,
    proto::v5::client_frame::Body,
};

#[path = "wire.rs"]
mod wire;

pub fn handles(body: &Body) -> bool {
    wire::is_device_body(body)
}

fn error(code: i32) -> StorageError {
    StorageError {
        code,
        message: match code {
            1 => "invalid request",
            2 => "capability required",
            3 => "unauthorized",
            10 => "rate limited",
            _ => "internal error",
        }
        .into(),
    }
}

async fn actor<S: crate::net::outbound::MessageSink>(
    ctx: &Ctx<'_, S>,
    sid: &str,
) -> std::result::Result<Phase1Actor, StorageError> {
    let s = session::get(&ctx.state.sessions, sid)
        .await
        .ok_or_else(|| error(3))?;
    if !s
        .capabilities
        .contains(&crate::proto::v5::Capability::DeviceDelivery)
    {
        return Err(error(2));
    }
    if !ctx.state.rate_limiter.try_consume(sid) {
        return Err(error(10));
    }
    // This is the admitted Central identity and AUTH key, never a payload selector.
    // Storage revalidates both format and durable ownership in its transaction.
    Ok(Phase1Actor {
        account_id: s.account_id,
        device_id: s.user_id,
    })
}

fn safe_error(e: StorageError) -> StorageError {
    if (1..=11).contains(&e.code)
        && !e.message.is_empty()
        && e.message.is_ascii()
        && e.message.len() <= 160
    {
        e
    } else {
        error(11)
    }
}

/// Execute one migrated device/blob command and answer with its v5 result body
/// or a top-level v5 `Error` echoing the same frame request id.
///
/// # Errors
/// Propagates transport write/sequence failures, never operation errors.
pub async fn handle<S: crate::net::outbound::MessageSink>(
    ctx: &mut Ctx<'_, S>,
    session_id: &str,
    request_id: u64,
    body: Body,
) -> Result<()> {
    let Some(request) = wire::Request::parse(request_id, body) else {
        return ctx
            .outbound
            .send(ServerMessage::ErrorV5(crate::proto::v5::Error {
                code: crate::proto::v5::ErrorCode::NotSupported as i32,
                message: "unknown request body".into(),
                retry_after_ms: 0,
                protocol_min: 0,
                protocol_max: 0,
            }))
            .await;
    };
    let outcome: std::result::Result<ServerMessage, StorageError> = match actor(ctx, session_id)
        .await
    {
        Err(e) => Err(e),
        Ok(a) => match request {
            wire::Request::Device(request) => {
                match ctx.state.storage.phase1_device(&a, &request).await {
                    Ok(reply) => wire::device_response(reply).ok_or_else(|| error(11)),
                    Err(e) => Err(e),
                }
            }
            wire::Request::Queue(request) => {
                match ctx.state.storage.phase1_to_device(&a, &request).await {
                    Ok(reply) => wire::queue_response(reply).ok_or_else(|| error(11)),
                    Err(e) => Err(e),
                }
            }
            wire::Request::Blob(request) => match ctx.state.storage.phase1_blob(&a, &request).await
            {
                Ok(reply) => wire::blob_response(reply).ok_or_else(|| error(11)),
                Err(e) => Err(e),
            },
        },
    };
    let message = match outcome {
        Ok(message) => {
            // Check the complete encoded response, including correlation and wrapper,
            // on successes, storage errors, and persisted receipt replays.
            if message.server_frame(request_id).encoded_len() > 1_048_576 {
                wire::error_frame(error(11))
            } else {
                message
            }
        }
        Err(e) => wire::error_frame(safe_error(e)),
    };
    ctx.outbound.send(message).await
}
