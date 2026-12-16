//! LNEx v5 control framing: a 4-byte big-endian length followed by one protobuf
//! `ClientFrame` or `ServerFrame`. There are no flags, packet ids or sequence numbers on
//! the wire; old packets travel inside the temporary `LegacyPacket` body.
use anyhow::{Context, Result};
use prost::Message;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::proto::{
    ErrorCode, ErrorPayload, PacketHeader, PacketId, PongPayload,
    v5::{self, ClientFrame, ServerFrame, client_frame, server_frame},
};

const MAX_PAYLOAD: u32 = v5::frame::MAX_FRAME_LEN;

/// Write one 4-byte length prefixed protobuf body.
pub async fn write_frame(stream: &mut (impl AsyncWrite + Unpin), body: &[u8]) -> Result<()> {
    let data = v5::frame::encode_frame(body)?;
    stream.write_all(&data).await?;
    Ok(())
}

/// Read one frame, validating the announced length before reading or allocating its body.
pub async fn read_frame(stream: &mut (impl AsyncRead + Unpin)) -> Result<Vec<u8>> {
    let mut prefix = [0u8; 4];
    stream
        .read_exact(&mut prefix)
        .await
        .context("connection closed before frame length")?;
    let len = v5::frame::parse_frame_len(prefix)?;
    let mut body = vec![0u8; len];
    stream
        .read_exact(&mut body)
        .await
        .context("connection closed inside frame")?;
    Ok(body)
}

pub async fn read_client_frame(stream: &mut (impl AsyncRead + Unpin)) -> Result<ClientFrame> {
    let body = read_frame(stream).await?;
    ClientFrame::decode(body.as_slice()).context("invalid ClientFrame")
}

pub async fn send_client_frame(
    stream: &mut (impl AsyncWrite + Unpin),
    frame: &ClientFrame,
) -> Result<()> {
    write_frame(stream, &frame.encode_to_vec()).await
}

pub async fn read_server_frame(stream: &mut (impl AsyncRead + Unpin)) -> Result<ServerFrame> {
    let body = read_frame(stream).await?;
    ServerFrame::decode(body.as_slice()).context("invalid ServerFrame")
}

pub async fn send_server_frame(
    stream: &mut (impl AsyncWrite + Unpin),
    frame: &ServerFrame,
) -> Result<()> {
    write_frame(stream, &frame.encode_to_vec()).await
}

/// Send one v5 `Error` frame.
pub async fn send_error(
    stream: &mut (impl AsyncWrite + Unpin),
    request_id: u64,
    error: v5::Error,
) -> Result<()> {
    send_server_frame(
        stream,
        &ServerFrame {
            request_id,
            body: Some(server_frame::Body::Error(error)),
        },
    )
    .await
}

/// Compatibility helper: send a legacy packet inside a v5 `ServerFrame` (push id 0).
pub async fn send_packet(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    id: PacketId,
    seq: &mut u32,
    payload: &[u8],
) -> Result<()> {
    anyhow::ensure!(
        payload.len() <= MAX_PAYLOAD as usize,
        "payload too large: {}",
        payload.len()
    );
    let frame = ServerFrame {
        request_id: 0,
        body: Some(server_frame::Body::Legacy(v5::LegacyPacket {
            packet_id: id as u32,
            payload: payload.to_vec(),
        })),
    };
    *seq = seq.wrapping_add(1);
    send_server_frame(stream, &frame).await
}

/// Send one session frame. The sequence counter is internal only and never put on the wire.
pub async fn send_frame(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    id: PacketId,
    seq: &mut u32,
    payload: &[u8],
) -> Result<()> {
    anyhow::ensure!(*seq < u32::MAX, "session sequence exhausted");
    send_packet(stream, id, seq, payload).await
}

/// Send one v5 frame with an explicit request id (the connection layer uses this for
/// answers and pushes).
pub async fn send_server_message(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    request_id: u64,
    id: PacketId,
    payload: &[u8],
) -> Result<()> {
    anyhow::ensure!(
        payload.len() <= MAX_PAYLOAD as usize,
        "payload too large: {}",
        payload.len()
    );
    send_server_frame(
        stream,
        &ServerFrame {
            request_id,
            body: Some(server_frame::Body::Legacy(v5::LegacyPacket {
                packet_id: id as u32,
                payload: payload.to_vec(),
            })),
        },
    )
    .await
}

/// Compatibility: read a v5 `ServerFrame` and expose its legacy body as the old header.
pub async fn read_packet(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
) -> Result<(PacketHeader, Vec<u8>)> {
    let frame = read_server_frame(stream).await?;
    let (packet_id, payload) = match frame.body.context("empty ServerFrame")? {
        server_frame::Body::Legacy(legacy) => {
            let id = u16::try_from(legacy.packet_id).context("packet id out of range")?;
            (id, legacy.payload)
        }
        server_frame::Body::Pong(pong) => (
            PacketId::Pong as u16,
            PongPayload {
                timestamp: pong.timestamp,
            }
            .encode_to_vec(),
        ),
        server_frame::Body::Error(error) => {
            (PacketId::Error as u16, legacy_error(&error).encode_to_vec())
        }
        other => anyhow::bail!("unsupported server frame body: {other:?}"),
    };
    let header = PacketHeader {
        packet_id,
        flags: 0,
        sequence: 0,
        payload_length: payload.len() as u32,
    };
    Ok((header, payload))
}

fn legacy_error(error: &v5::Error) -> ErrorPayload {
    let code = match v5::codes::error_code_or_internal(error.code) {
        v5::ErrorCode::UnsupportedVersion => ErrorCode::VersionMismatch,
        v5::ErrorCode::AuthFailed => ErrorCode::AuthFailed,
        v5::ErrorCode::SessionExpired => ErrorCode::SessionExpired,
        v5::ErrorCode::Forbidden => ErrorCode::PermissionDenied,
        v5::ErrorCode::NotFound => ErrorCode::ChannelNotFound,
        v5::ErrorCode::RateLimited => ErrorCode::RateLimited,
        v5::ErrorCode::InvalidRequest => ErrorCode::InvalidPacket,
        v5::ErrorCode::Unavailable => ErrorCode::NodeUnavailable,
        _ => ErrorCode::Internal,
    };
    ErrorPayload {
        code: code as u32,
        message: error.message.clone(),
    }
}

/// Compatibility: forward a pre-encoded v4 packet (`header || payload`) as a legacy frame.
pub async fn deliver_frame(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    seq: &mut u32,
    raw_data: &[u8],
) -> Result<()> {
    if raw_data.len() < PacketHeader::SIZE {
        return Err(anyhow::anyhow!("deliver: packet too short"));
    }
    let raw_hdr = PacketHeader::from_bytes(
        raw_data[..PacketHeader::SIZE]
            .try_into()
            .map_err(|_| anyhow::anyhow!("deliver: bad header"))?,
    );
    let pid = PacketId::from_u16(raw_hdr.packet_id)
        .ok_or_else(|| anyhow::anyhow!("deliver: unknown packet id 0x{:04X}", raw_hdr.packet_id))?;
    send_frame(stream, pid, seq, &raw_data[PacketHeader::SIZE..]).await
}

/// Incremental v5 frame reader. State survives cancellation by broadcast delivery; the
/// length is validated as soon as the four prefix bytes are available.
#[derive(Default)]
pub struct FrameReader {
    bytes: Vec<u8>,
}
impl FrameReader {
    pub async fn read(&mut self, stream: &mut (impl AsyncRead + Unpin)) -> Result<ClientFrame> {
        loop {
            if self.bytes.len() >= 4 {
                let prefix: [u8; 4] = self.bytes[..4]
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("short frame prefix"))?;
                let len = v5::frame::parse_frame_len(prefix)?;
                let needed = 4 + len;
                if self.bytes.len() == needed {
                    let body = self.bytes[4..].to_vec();
                    self.bytes.clear();
                    return ClientFrame::decode(body.as_slice()).context("invalid ClientFrame");
                }
                let mut chunk = [0u8; 8192];
                let limit = (needed - self.bytes.len()).min(chunk.len());
                let count = stream.read(&mut chunk[..limit]).await?;
                anyhow::ensure!(count > 0, "connection closed during frame");
                self.bytes.extend_from_slice(&chunk[..count]);
            } else {
                let mut chunk = [0u8; 4];
                let limit = 4 - self.bytes.len();
                let count = stream.read(&mut chunk[..limit]).await?;
                anyhow::ensure!(count > 0, "connection closed during frame");
                self.bytes.extend_from_slice(&chunk[..count]);
            }
        }
    }
}

/// Encode a v4 error payload body into a v5 `Error` frame (used by the legacy plaintext
/// rejection path).
pub fn v5_error_from_v4(error: &ErrorPayload) -> v5::Error {
    let code = ErrorCode::from_u32(error.code)
        .map(v5::codes::from_v4)
        .unwrap_or(v5::ErrorCode::Internal);
    v5::Error {
        code: code as i32,
        message: error.message.clone(),
        ..Default::default()
    }
}

/// Legacy converter used by `reject_legacy`: unsupported pre-TLS peers get an explicit
/// v5 `UNSUPPORTED_VERSION` error with the advertised protocol range.
pub fn unsupported_version_error(message: &str) -> v5::Error {
    v5::Error {
        code: v5::ErrorCode::UnsupportedVersion as i32,
        message: message.into(),
        retry_after_ms: 0,
        protocol_min: 5,
        protocol_max: 5,
    }
}

/// Encode a legacy packet as a v5 client frame with a nonzero request id (test helper).
#[allow(dead_code, reason = "kept for compatibility with legacy wire tests")]
pub fn legacy_client_frame(request_id: u64, id: PacketId, payload: &[u8]) -> ClientFrame {
    ClientFrame {
        request_id,
        body: Some(client_frame::Body::Legacy(v5::LegacyPacket {
            packet_id: id as u32,
            payload: payload.to_vec(),
        })),
    }
}

/// Send a legacy client packet in a v5 frame for old session-loop tests.
pub async fn send_legacy_client(
    stream: &mut (impl AsyncWrite + Unpin),
    request_id: u64,
    id: PacketId,
    payload: &[u8],
) -> Result<()> {
    send_client_frame(stream, &legacy_client_frame(request_id, id, payload)).await
}

#[cfg(test)]
#[path = "../../tests/unit/net/net_io.rs"]
mod reader_tests;
