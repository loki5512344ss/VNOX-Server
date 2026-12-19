use std::sync::{Arc, atomic::AtomicUsize};
use tokio::io::DuplexStream;
use tokio::task::JoinHandle;
use vnox_gateway::{
    bootstrap::server_identity::ServerIdentity,
    domain::{
        channels::{self, ChannelKind},
        config::Config,
        session,
        storage::Storage,
    },
    handler,
    net::{io, state::State},
    proto::v5::{self, ClientFrame, ServerFrame, client_frame::Body},
};

pub const ALICE_ACCOUNT: &str = "11111111-1111-4111-8111-111111111111";
pub const BOB_ACCOUNT: &str = "22222222-2222-4222-8222-222222222222";

pub struct Fixture {
    pub state: State,
    pub alice: String,
    pub bob: String,
}

pub async fn fixture(capabilities: Vec<v5::Capability>, admin: bool) -> Fixture {
    let storage = Storage::connect_sqlite(":memory:").await.unwrap();
    let mut config: Config = toml::from_str(include_str!("../../../../dev/config.toml")).unwrap();
    config.gateway.message_rate_per_sec = Some(1000.0);
    config.gateway.message_rate_burst = Some(1000);
    if admin {
        config.gateway.admin_account_ids = vec![ALICE_ACCOUNT.into()];
        config.gateway.validate_admin_accounts().unwrap();
    }
    let dir = std::env::temp_dir().join(format!("v5-chat-identity-{}", uuid::Uuid::new_v4()));
    let identity = ServerIdentity::load_or_generate(&dir).unwrap();
    tokio::fs::remove_dir_all(dir).await.unwrap();
    let (broadcast, _) = tokio::sync::broadcast::channel(64);
    let state = State::new(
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
    );
    let alice = session::create(&state.sessions, "device-a".into(), "Alice".into()).await;
    let bob = session::create(&state.sessions, "device-b".into(), "Bob".into()).await;
    {
        let mut sessions = state.sessions.write().await;
        let a = sessions.get_mut(&alice.session_id).unwrap();
        a.account_id = ALICE_ACCOUNT.into();
        a.avatar_url = "/v1/avatars/alice".into();
        a.capabilities = capabilities.clone();
        let b = sessions.get_mut(&bob.session_id).unwrap();
        b.account_id = BOB_ACCOUNT.into();
        b.avatar_url = "/v1/avatars/bob".into();
        b.capabilities = capabilities;
    }
    Fixture {
        state,
        alice: alice.session_id,
        bob: bob.session_id,
    }
}

pub fn connect(f: &Fixture, sid: &str) -> Client {
    let (mut server, stream) = tokio::io::duplex(1_048_576);
    let state = f.state.clone();
    let sid = sid.to_owned();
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
    Client { task, stream }
}

pub struct Client {
    task: JoinHandle<anyhow::Result<()>>,
    stream: DuplexStream,
}

impl Client {
    pub async fn send(&mut self, request_id: u64, body: Body) -> ServerFrame {
        io::send_client_frame(
            &mut self.stream,
            &ClientFrame {
                request_id,
                body: Some(body),
            },
        )
        .await
        .unwrap();
        self.read().await
    }

    pub async fn read(&mut self) -> ServerFrame {
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            io::read_server_frame(&mut self.stream),
        )
        .await
        .unwrap()
        .unwrap()
    }

    pub async fn send_empty_body(&mut self, request_id: u64) -> ServerFrame {
        io::send_client_frame(
            &mut self.stream,
            &ClientFrame {
                request_id,
                body: None,
            },
        )
        .await
        .unwrap();
        self.read().await
    }

    pub async fn ping(&mut self, request_id: u64) {
        let frame = self
            .send(request_id, Body::Ping(v5::Ping { timestamp: 42 }))
            .await;
        assert_eq!(frame.request_id, request_id);
        assert!(matches!(
            frame.body,
            Some(v5::server_frame::Body::Pong(v5::Pong { timestamp: 42 }))
        ));
    }

    pub async fn stop(self) {
        let Client { task, stream } = self;
        drop(stream);
        let _ = task.await;
    }
}

pub async fn enter_text(f: &Fixture, sid: &str, channel: &str) {
    channels::join(&f.state.channels, channel, sid).await;
    f.state
        .sessions
        .write()
        .await
        .get_mut(sid)
        .unwrap()
        .channel_id = Some(channel.into());
}

pub async fn seed_message(f: &Fixture, id: &str, sender: &str, channel: &str, content: &str) {
    let message = v5::ChatMessage {
        message_id: id.into(),
        channel_id: channel.into(),
        sender_id: sender.into(),
        content: content.into(),
        timestamp: 123,
        edited: false,
        reply_to: None,
    };
    f.state
        .storage
        .save_webhook_message(&message, None)
        .await
        .unwrap();
}

pub async fn seed_channel(f: &Fixture, id: &str, name: &str, kind: ChannelKind) {
    f.state
        .storage
        .create_channel(id, name, kind.as_str(), None)
        .await
        .unwrap();
    channels::create(&f.state.channels, id, name, kind, None).await;
}

pub fn error_code(frame: &ServerFrame) -> v5::ErrorCode {
    let Some(v5::server_frame::Body::Error(error)) = &frame.body else {
        panic!("expected top-level Error, got {:?}", frame.body);
    };
    v5::codes::error_code_or_internal(error.code)
}
