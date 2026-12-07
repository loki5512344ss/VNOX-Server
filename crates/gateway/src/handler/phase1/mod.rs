//! Bounded, session-authorized Phase 1 commands on the existing LNEx stream.
use anyhow::Result;
use prost::Message;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::{
    domain::{
        session,
        storage::phase1::{Phase1Actor, Phase1Result},
    },
    handler::Ctx,
    net::io,
    proto::{
        DeviceRequest, DeviceResult, ErrorCode, OpaqueBlobRequest, OpaqueBlobResult, PacketId,
        Phase1Error, ToDeviceRequest, ToDeviceResult, device_result, opaque_blob_result,
        to_device_result, to_payload,
    },
};

#[path = "correlation.rs"]
mod correlation;

fn error(code: i32) -> Phase1Error {
    Phase1Error {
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

async fn actor<S: AsyncRead + AsyncWrite + Unpin>(
    ctx: &Ctx<'_, S>,
    sid: &str,
) -> Phase1Result<Phase1Actor> {
    let s = session::get(&ctx.state.sessions, sid)
        .await
        .ok_or_else(|| error(3))?;
    if !s.client_features.lnex_phase1 {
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

fn safe_error(e: Phase1Error) -> Phase1Error {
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

// Each instantiation uses the generated typed oneofs and the reviewed Storage API.
// In particular, there is no replacement service or handler-local mutation budget.
macro_rules! command {
    ($ctx:expr, $sid:expr, $payload:expr, $max:expr, $request:ty,
     $result:ident, $outcome:ident, $method:ident, $pid:expr) => {{
        let payload = $payload;
        // Check ORIGINAL bytes before prost can allocate for unknown/repeated fields.
        let decoded = if payload.len() <= $max {
            <$request>::decode(payload).ok()
        } else {
            None
        };
        let request_id = match decoded.as_ref() {
            Some(r) if correlation::uuid(&r.request_id) => r.request_id.clone(),
            Some(_) => String::new(),
            None if payload.len() <= $max => correlation::recover(payload),
            // Never trust a prefix: an oversized suffix may replace tag 1.
            // Refuse correlation without scanning or decoding oversized bytes.
            None => String::new(),
        };
        let outcome = match actor($ctx, $sid).await {
            Err(e) => $outcome::Outcome::Error(e),
            Ok(a) => match decoded {
                Some(r) if !request_id.is_empty() => {
                    match $ctx.state.storage.$method(&a, &r).await {
                        Ok(reply) => $outcome::Outcome::Result(reply),
                        Err(e) => $outcome::Outcome::Error(safe_error(e)),
                    }
                }
                _ => $outcome::Outcome::Error(error(1)),
            },
        };
        let mut response = $result {
            request_id,
            outcome: Some(outcome),
        };
        let mut bytes = to_payload(&response);
        // Check the full protobuf, including correlation and all wrapper overhead,
        // on successes, storage errors, and persisted send/claim receipt replays.
        if bytes.len() > 1_048_576 {
            response.outcome = Some($outcome::Outcome::Error(error(11)));
            bytes = to_payload(&response);
        }
        io::send_frame($ctx.stream, $pid, $ctx.seq, &bytes).await
    }};
}

/// Execute a Phase 1 command, returning application errors on the same stream.
///
/// # Errors
/// Propagates transport write/sequence failures, never Storage business errors.
pub async fn handle<S: AsyncRead + AsyncWrite + Unpin>(
    ctx: &mut Ctx<'_, S>,
    session_id: &str,
    pid: PacketId,
    payload: &[u8],
) -> Result<()> {
    match pid {
        PacketId::DeviceRequest => command!(
            ctx,
            session_id,
            payload,
            32 * 1024,
            DeviceRequest,
            DeviceResult,
            device_result,
            phase1_device,
            PacketId::DeviceResult
        ),
        PacketId::ToDeviceRequest => command!(
            ctx,
            session_id,
            payload,
            24 * 1024,
            ToDeviceRequest,
            ToDeviceResult,
            to_device_result,
            phase1_to_device,
            PacketId::ToDeviceResult
        ),
        PacketId::OpaqueBlobRequest => command!(
            ctx,
            session_id,
            payload,
            68 * 1024,
            OpaqueBlobRequest,
            OpaqueBlobResult,
            opaque_blob_result,
            phase1_blob,
            PacketId::OpaqueBlobResult
        ),
        _ => {
            io::send_error(
                ctx.stream,
                ctx.seq,
                ErrorCode::InvalidPacket,
                "invalid phase1 command",
            )
            .await
        }
    }
}
