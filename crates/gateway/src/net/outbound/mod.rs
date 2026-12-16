//! Typed output boundary. Awaiting a send includes the actual connection write.
use anyhow::Result;
use prost::Message;
use tokio::io::{AsyncRead, AsyncWrite};

mod message;
mod run;
pub use message::ServerMessage;
pub use run::run_session;

/// Encode a typed message as a v5 `ServerFrame` with `request_id = 0` (push form).
pub fn encode(message: &ServerMessage, _sequence: u32) -> Vec<u8> {
    let frame = message.server_frame(0);
    let body = frame.encode_to_vec();
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(&body);
    out
}

/// Receives server messages in order, applying backpressure until delivery completes.
pub trait MessageSink: Send {
    fn send(&mut self, message: ServerMessage) -> impl Future<Output = Result<()>> + Send;
}

/// Session transport; only this layer owns the outbound stream and the request correlation.
pub struct SessionSink<'a, S> {
    stream: &'a mut S,
    sequence: &'a mut u32,
    request_id: u64,
}

impl<'a, S> SessionSink<'a, S> {
    pub fn new(stream: &'a mut S, sequence: &'a mut u32) -> Self {
        Self {
            stream,
            sequence,
            request_id: 0,
        }
    }

    /// Set the client request id echoed by all answers sent during this request.
    pub fn set_request_id(&mut self, request_id: u64) {
        self.request_id = request_id;
    }

    pub fn request_id(&self) -> u64 {
        self.request_id
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin + Send> MessageSink for SessionSink<'_, S> {
    async fn send(&mut self, message: ServerMessage) -> Result<()> {
        anyhow::ensure!(*self.sequence < u32::MAX, "session sequence exhausted");
        let frame = message.server_frame(self.request_id);
        *self.sequence += 1;
        super::io::send_server_frame(self.stream, &frame).await
    }
}
