use crate::db;
use std::sync::{Arc, atomic::AtomicUsize};
use tokio::io::DuplexStream;
use tokio::task::JoinHandle;
use vnox_gateway::{
    bootstrap::server_identity::ServerIdentity,
    domain::{channels, config::Config, session},
    handler,
    net::{io, state::State},
    proto::v5::{self, ClientFrame, ServerFrame, client_frame::Body},
};

pub struct Fixture {
    pub state: State,
    pub path: String,
}

pub fn user(n: u32) -> String {
    format!("{n:064x}")
}

pub async fn fixture() -> Fixture {
    let (storage, path) = db::database().await;
    let mut config: Config = toml::from_str(include_str!("../../../../dev/config.toml")).unwrap();
    config.gateway.message_rate_per_sec = Some(0.0);
    config.gateway.message_rate_burst = Some(1000);
    let dir = format!(
        "{}/v5-social-identity-{}",
        std::env::temp_dir().display(),
        db::account()
    );
    let identity = ServerIdentity::load_or_generate(std::path::Path::new(&dir)).unwrap();
    tokio::fs::remove_dir_all(dir).await.unwrap();
    let state = State::new(
        session::new_store(),
        channels::new_store(),
        Arc::new(storage),
        Arc::new(config),
        Arc::new(identity),
        tokio::sync::broadcast::channel(64).0,
        vnox_gateway::admin::metrics::Metrics::new(),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        None,
    );
    Fixture { state, path }
}

impl Fixture {
    pub async fn add_session(&self, user_id: &str, nickname: &str) -> String {
        session::create(
            &self.state.sessions,
            user_id.to_owned(),
            nickname.to_owned(),
        )
        .await
        .session_id
    }

    pub fn connect(&self, sid: &str) -> (JoinHandle<anyhow::Result<()>>, DuplexStream) {
        let (mut server, peer) = tokio::io::duplex(1_048_576);
        let state = self.state.clone();
        let sid = sid.to_owned();
        let mut rx = self.state.broadcast.subscribe();
        let task = tokio::spawn(async move {
            let mut seq = 0;
            handler::run_session(
                &mut server,
                "127.0.0.1:9".parse().unwrap(),
                &mut seq,
                &sid,
                &state,
                &mut rx,
            )
            .await
        });
        (task, peer)
    }

    pub async fn cleanup(self) {
        let path = self.path.clone();
        drop(self);
        tokio::fs::remove_file(path).await.unwrap();
    }
}

pub async fn send(peer: &mut DuplexStream, request_id: u64, body: Body) -> ServerFrame {
    io::send_client_frame(
        peer,
        &ClientFrame {
            request_id,
            body: Some(body),
        },
    )
    .await
    .unwrap();
    let frame = io::read_server_frame(peer).await.unwrap();
    assert_eq!(frame.request_id, request_id);
    frame
}

pub async fn push(peer: &mut DuplexStream) -> ServerFrame {
    let frame = io::read_server_frame(peer).await.unwrap();
    assert_eq!(frame.request_id, 0, "pushes use request_id 0");
    frame
}

pub async fn ping(peer: &mut DuplexStream, request_id: u64) -> v5::Pong {
    let frame = send(peer, request_id, Body::Ping(v5::Ping { timestamp: 42 })).await;
    let Some(v5::server_frame::Body::Pong(pong)) = frame.body else {
        panic!("expected Pong");
    };
    pong
}

pub async fn stop(task: JoinHandle<anyhow::Result<()>>, peer: DuplexStream) {
    drop(peer);
    let _ = task.await;
}

pub fn error_code(frame: ServerFrame) -> v5::ErrorCode {
    let Some(v5::server_frame::Body::Error(error)) = frame.body else {
        panic!("expected top-level Error");
    };
    v5::codes::error_code_or_internal(error.code)
}
