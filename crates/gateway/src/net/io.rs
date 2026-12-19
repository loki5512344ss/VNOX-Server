//! LNEx v5 control framing: a 4-byte big-endian length followed by one protobuf
//! `ClientFrame` or `ServerFrame`. There are no flags, packet ids or sequence numbers on
//! the wire.
use anyhow::{Context, Result};
use prost::Message;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::proto::v5::{self, ClientFrame, ServerFrame, server_frame};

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

/// Unsupported pre-TLS peers get an explicit v5 `UNSUPPORTED_VERSION` error with the
/// advertised protocol range.
pub fn unsupported_version_error(message: &str) -> v5::Error {
    v5::Error {
        code: v5::ErrorCode::UnsupportedVersion as i32,
        message: message.into(),
        retry_after_ms: 0,
        protocol_min: 5,
        protocol_max: 5,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/net/net_io.rs"]
mod reader_tests;
