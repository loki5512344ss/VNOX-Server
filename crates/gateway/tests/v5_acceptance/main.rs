//! Acceptance cases from `VNOX-Documentation/agent/protocol/v5.md`.
#![allow(
    clippy::unwrap_used,
    reason = "integration tests use explicit assertions"
)]

mod framing;
mod handshake;
#[path = "session.rs"]
mod session_cases;

use ed25519_dalek::SigningKey;
use prost::Message;
use std::sync::{Arc, atomic::AtomicUsize};
use tokio::io::AsyncWriteExt;
use vnox_gateway::{
    bootstrap::server_identity::ServerIdentity,
    domain::{channels, config::Config, session, storage::Storage},
    net::{io, state::State},
    proto::v5::{self, ClientFrame, ServerFrame, client_frame, server_frame},
};

async fn state() -> State {
    let storage = Storage::connect_sqlite(":memory:").await.unwrap();
    let mut config: Config = toml::from_str(include_str!("../../../../dev/config.toml")).unwrap();
    config.gateway.central_account = Some(vnox_gateway::domain::config::CentralAccountConfig {
        issuer: "8a1495ae-7174-4d22-94a5-080f61aa1691".into(),
        public_key: hex::encode(SigningKey::from_bytes(&[73; 32]).verifying_key().to_bytes()),
    });
    let dir = std::env::temp_dir().join(format!("vnox-v5-accept-{}", uuid::Uuid::new_v4()));
    let identity = ServerIdentity::load_or_generate(&dir).unwrap();
    let _ = std::fs::remove_dir_all(dir);
    let (broadcast, _) = tokio::sync::broadcast::channel(16);
    State::new(
        session::new_store(),
        channels::new_store(),
        Arc::new(storage),
        Arc::new(config),
        Arc::new(identity),
        broadcast,
        vnox_gateway::admin::metrics::Metrics::new(),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        None,
    )
}

async fn write_raw(stream: &mut tokio::io::DuplexStream, body: &[u8]) {
    let mut frame = (body.len() as u32).to_be_bytes().to_vec();
    frame.extend_from_slice(body);
    stream.write_all(&frame).await.unwrap();
}

async fn read_hello(peer: &mut tokio::io::DuplexStream) -> (ServerFrame, server_frame::Body) {
    let frame = io::read_server_frame(peer).await.unwrap();
    let body = frame.body.clone().unwrap();
    (frame, body)
}
