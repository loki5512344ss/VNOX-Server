//! Typed output boundary. Awaiting a send includes the actual connection write.
use anyhow::Result;
use tokio::io::{AsyncRead, AsyncWrite};

mod message;
mod run;
pub use message::ServerMessage;
pub use run::run_session;

/// Encode a typed message with the existing LNEx framing.
pub fn encode(message: &ServerMessage, sequence: u32) -> Vec<u8> {
    let (id, payload) = message.payload();
    crate::proto::encode_packet(id, sequence, &payload)
}

/// Receives server messages in order, applying backpressure until delivery completes.
pub trait MessageSink: Send {
    fn send(&mut self, message: ServerMessage) -> impl Future<Output = Result<()>> + Send;
}

/// Session transport; only this layer owns the outbound sequence and stream.
pub struct SessionSink<'a, S> {
    stream: &'a mut S,
    sequence: &'a mut u32,
}

impl<'a, S> SessionSink<'a, S> {
    pub fn new(stream: &'a mut S, sequence: &'a mut u32) -> Self {
        Self { stream, sequence }
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin + Send> MessageSink for SessionSink<'_, S> {
    async fn send(&mut self, message: ServerMessage) -> Result<()> {
        let (id, payload) = message.payload();
        super::io::send_frame(self.stream, id, self.sequence, &payload).await
    }
}
