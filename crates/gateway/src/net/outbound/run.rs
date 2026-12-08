use anyhow::Result;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::broadcast;
use tracing::warn;

use super::{MessageSink, ServerMessage, SessionSink};
use crate::{
    handler::{Ctx, deliver::deliver_frame, dispatch},
    net::{
        io,
        state::{BroadcastMsg, State},
    },
    proto::{ErrorCode, ErrorPayload, PacketId},
};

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
                let (hdr, payload) = result?;
                let mut outbound = SessionSink::new(stream, seq);
                let pid = match PacketId::from_u16(hdr.packet_id) {
                    Some(p) => p,
                    None => {
                        warn!("{addr} unknown 0x{:04X}", hdr.packet_id);
                        outbound.send(ServerMessage::Error(ErrorPayload {
                            code: ErrorCode::InvalidPacket as u32,
                            message: "unknown packet".into(),
                        })).await?;
                        continue;
                    }
                };
                dispatch(&mut Ctx { outbound: &mut outbound, state }, session_id, pid, &payload, addr).await?;
                if pid == PacketId::Disconnect { return Ok(()); }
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
