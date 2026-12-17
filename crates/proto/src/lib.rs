mod framing;
mod packet;
pub mod v5;

pub mod lnex {
    include!(concat!(env!("OUT_DIR"), "/lnex.rs"));
}

pub use lnex::*;
pub use v5::{Ping, Pong, Session};

// Re-export everything so `crate::proto::X` works as before
pub use framing::{encode_packet, to_payload};
pub use packet::{ErrorCode, PacketHeader, PacketId, flags};

// ─── Backward-compat type aliases ────────────────────────────────
// Handshake and keepalive use the v5 core messages.
pub type SessionPayload = v5::Session;
pub type PingPayload = v5::Ping;
pub type PongPayload = v5::Pong;

// Error
pub type ErrorPayload = Error;

// Chat
pub type ChatMessagePayload = ChatMessage;
