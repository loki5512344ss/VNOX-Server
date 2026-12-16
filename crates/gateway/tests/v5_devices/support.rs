use crate::db;
use std::sync::{Arc, atomic::AtomicUsize};
use tokio::io::DuplexStream;
use tokio::task::JoinHandle;
use vnox_gateway::{
    bootstrap::server_identity::ServerIdentity,
    domain::{
        channels::{self, ChannelKind},
        config::Config,
        session,
        storage::phase1::Phase1Actor,
    },
    handler,
    net::{io, state::State},
    proto::v5::{self, ClientFrame, ServerFrame, client_frame::Body},
};

pub const LIVEKIT_SECTION: &str = r#"
[livekit]
url = "wss://[2001:db8::1]:7880"
api_key = "devkey"
api_secret = "devsecret-devsecret-devsecret-00"
enabled = true
"#;

pub struct Fixture {
    pub state: State,
    pub sid: String,
    pub actor: Phase1Actor,
    pub path: String,
}

pub async fn fixture(capabilities: Vec<v5::Capability>, livekit: bool) -> Fixture {
    let (storage, path) = db::database().await;
    let mut text = include_str!("../../../../dev/config.toml").to_owned();
    if livekit {
        text.push_str(LIVEKIT_SECTION);
    }
    let mut config: Config = toml::from_str(&text).unwrap();
    config.gateway.message_rate_per_sec = Some(f32::MIN_POSITIVE);
    config.gateway.message_rate_burst = Some(1000);
    let dir = format!(
        "{}/v5-devices-identity-{}",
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
    let actor = db::actor(&db::account(), 1);
    let sess = session::create(&state.sessions, actor.device_id.clone(), "fixture".into()).await;
    {
        let mut sessions = state.sessions.write().await;
        let s = sessions.get_mut(&sess.session_id).unwrap();
        s.account_id = actor.account_id.clone();
        s.capabilities = capabilities;
    }
    Fixture {
        state,
        sid: sess.session_id,
        actor,
        path,
    }
}

impl Fixture {
    pub fn connect(&self) -> (JoinHandle<anyhow::Result<()>>, DuplexStream) {
        let (mut server, peer) = tokio::io::duplex(1_048_576);
        let state = self.state.clone();
        let sid = self.sid.clone();
        let task = tokio::spawn(async move {
            let mut rx = state.broadcast.subscribe();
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

    pub async fn join_voice(&self, channel_id: &str) {
        channels::create(
            &self.state.channels,
            channel_id,
            "Voice",
            ChannelKind::Voice,
            None,
        )
        .await;
        channels::join(&self.state.channels, channel_id, &self.sid).await;
        self.state
            .sessions
            .write()
            .await
            .get_mut(&self.sid)
            .unwrap()
            .voice_channel_id = Some(channel_id.into());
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

pub fn bundle() -> v5::DeviceBundle {
    v5::DeviceBundle {
        identity_ed25519: vec![1; 32],
        identity_curve25519: vec![2; 32],
    }
}
