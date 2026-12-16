use anyhow::Result;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::broadcast;
use tracing::warn;

use super::{MessageSink, ServerMessage, SessionSink};
use crate::{
    domain::session,
    handler::{Ctx, deliver::deliver_frame, dispatch},
    net::{
        io,
        state::{BroadcastMsg, State},
    },
    proto::{
        PacketId,
        v5::{self, Capability, client_frame::Body},
    },
};

fn v5_error(code: v5::ErrorCode, message: &str) -> v5::Error {
    v5::Error {
        code: code as i32,
        message: message.to_owned(),
        retry_after_ms: 0,
        protocol_min: 0,
        protocol_max: 0,
    }
}

async fn direct_error<S: AsyncRead + AsyncWrite + Unpin + Send>(
    stream: &mut S,
    seq: &mut u32,
    request_id: u64,
    code: v5::ErrorCode,
    message: &str,
) -> Result<()> {
    anyhow::ensure!(*seq < u32::MAX, "session sequence exhausted");
    *seq += 1;
    io::send_error(stream, request_id, v5_error(code, message)).await
}

fn required_capability(pid: PacketId) -> Option<Capability> {
    match pid {
        PacketId::NodeSettingsRequest => Some(Capability::NodeSettings),
        PacketId::ForumRequest => Some(Capability::Forums),
        PacketId::ProfileUpdate => Some(Capability::LiveProfiles),
        _ => None,
    }
}

fn required_body_capability(body: &Option<Body>) -> Option<Capability> {
    match body {
        Some(
            Body::RegisterDevice(_)
            | Body::ListDevices(_)
            | Body::PublishPrekeys(_)
            | Body::ClaimPrekey(_)
            | Body::CountPrekeys(_)
            | Body::SendToDevice(_)
            | Body::PullToDevice(_)
            | Body::AckToDevice(_)
            | Body::PutBlob(_)
            | Body::GetBlob(_)
            | Body::DeleteBlob(_),
        ) => Some(Capability::DeviceDelivery),
        Some(Body::GetMediaSession(_)) => Some(Capability::LivekitVoice),
        _ => None,
    }
}

pub async fn run_session<S: AsyncRead + AsyncWrite + Unpin + Send>(
    stream: &mut S,
    addr: std::net::SocketAddr,
    seq: &mut u32,
    session_id: &str,
    state: &State,
    bcast_rx: &mut broadcast::Receiver<BroadcastMsg>,
) -> Result<()> {
    let mut reader = io::FrameReader::default();
    loop {
        tokio::select! {
            result = reader.read(stream) => {
                let frame = result?;
                let request_id = frame.request_id;
                if request_id == 0 {
                    direct_error(
                        stream,
                        seq,
                        0,
                        v5::ErrorCode::InvalidRequest,
                        "request_id must be nonzero",
                    ).await?;
                    continue;
                }
                if let Some(cap) = required_body_capability(&frame.body) {
                    let allowed = session::get(&state.sessions, session_id)
                        .await
                        .is_some_and(|s| s.capabilities.contains(&cap));
                    if !allowed {
                        direct_error(
                            stream,
                            seq,
                            request_id,
                            v5::ErrorCode::CapabilityRequired,
                            "capability was not negotiated",
                        ).await?;
                        continue;
                    }
                }
                match frame.body {
                    Some(Body::Ping(ping)) => {
                        let mut outbound = SessionSink::new(stream, seq);
                        outbound.set_request_id(request_id);
                        outbound
                            .send(ServerMessage::Pong(crate::proto::PongPayload {
                                timestamp: ping.timestamp,
                            }))
                            .await?;
                    }
                    Some(Body::Legacy(legacy)) => {
                        let pid = u16::try_from(legacy.packet_id)
                            .ok()
                            .and_then(PacketId::from_u16);
                        let Some(pid) = pid else {
                            warn!("{addr} unknown legacy packet {}", legacy.packet_id);
                            direct_error(
                                stream,
                                seq,
                                request_id,
                                v5::ErrorCode::NotSupported,
                                "unknown legacy packet",
                            ).await?;
                            continue;
                        };
                        if let Some(cap) = required_capability(pid) {
                            let allowed = session::get(&state.sessions, session_id)
                                .await
                                .is_some_and(|s| s.capabilities.contains(&cap));
                            if !allowed {
                                direct_error(
                                    stream,
                                    seq,
                                    request_id,
                                    v5::ErrorCode::CapabilityRequired,
                                    "capability was not negotiated",
                                ).await?;
                                continue;
                            }
                        }
                        let mut outbound = SessionSink::new(stream, seq);
                        outbound.set_request_id(request_id);
                        dispatch(
                            &mut Ctx { outbound: &mut outbound, state },
                            session_id,
                            pid,
                            &legacy.payload,
                            addr,
                        )
                        .await?;
                        if pid == PacketId::Disconnect { return Ok(()); }
                    }
                    Some(body) if crate::handler::chat::handles(&body) => {
                        let mut outbound = SessionSink::new(stream, seq);
                        outbound.set_request_id(request_id);
                        let mut ctx = Ctx { outbound: &mut outbound, state };
                        crate::handler::chat::handle(&mut ctx, session_id, body, addr).await?;
                    }
                    Some(body) if crate::handler::devices::handles(&body) => {
                        let mut outbound = SessionSink::new(stream, seq);
                        outbound.set_request_id(request_id);
                        let mut ctx = Ctx { outbound: &mut outbound, state };
                        crate::handler::devices::handle(
                            &mut ctx,
                            session_id,
                            request_id,
                            body,
                        )
                        .await?;
                    }
                    Some(body) if crate::handler::social::handles(&body) => {
                        let mut outbound = SessionSink::new(stream, seq);
                        outbound.set_request_id(request_id);
                        let mut ctx = Ctx { outbound: &mut outbound, state };
                        crate::handler::social::handle(&mut ctx, session_id, body).await?;
                    }
                    Some(Body::BindInvite(request)) => {
                        let mut outbound = SessionSink::new(stream, seq);
                        outbound.set_request_id(request_id);
                        let mut ctx = Ctx { outbound: &mut outbound, state };
                        crate::handler::central::handle(&mut ctx, request_id, request).await?;
                    }
                    Some(Body::GetMediaSession(request)) => {
                        let mut outbound = SessionSink::new(stream, seq);
                        outbound.set_request_id(request_id);
                        let mut ctx = Ctx { outbound: &mut outbound, state };
                        crate::media::livekit::handle(
                            &mut ctx,
                            session_id,
                            request_id,
                            request,
                        )
                        .await?;
                    }
                    Some(Body::ClientAuth(_)) => {
                        direct_error(
                            stream,
                            seq,
                            request_id,
                            v5::ErrorCode::InvalidRequest,
                            "ClientAuth is only valid during the handshake",
                        ).await?;
                    }
                    Some(_) => {
                        direct_error(
                            stream,
                            seq,
                            request_id,
                            v5::ErrorCode::NotSupported,
                            "unknown frame body",
                        ).await?;
                    }
                    None => {
                        direct_error(
                            stream,
                            seq,
                            request_id,
                            v5::ErrorCode::NotSupported,
                            "unknown frame body",
                        ).await?;
                    }
                }
            }
            bcast = bcast_rx.recv() => {
                match bcast {
                    Ok(msg) => deliver_frame(&mut SessionSink::new(stream, seq), session_id, &msg, state).await?,
                    Err(broadcast::error::RecvError::Lagged(n)) => warn!("{addr} lagged {n}"),
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                }
            }
        }
    }
}
