use std::sync::{Arc, atomic::AtomicUsize};
use tokio::io::DuplexStream;
use tokio::task::JoinHandle;
use vnox_gateway::{
    bootstrap::server_identity::ServerIdentity,
    domain::{
        channels::{self, ChannelKind},
        config::Config,
        session,
        storage::{Storage, webhooks::Hook},
    },
    handler,
    net::{io, state::State},
    proto::v5::{self, ClientFrame, ServerFrame, client_frame::Body},
};

pub const ACCOUNT_ID: &str = "c3ebd30f-6bb4-4c31-9016-bec57e986c93";
pub const ISSUER_ID: &str = "8a1495ae-7174-4d22-94a5-080f61aa1691";
pub const SIGNING_SEED: [u8; 32] = [73; 32];
pub const DEVICE: [u8; 32] = [9; 32];

pub fn user_id() -> String {
    hex::encode(DEVICE)
}

pub struct Fixture {
    pub state: State,
    pub sid: String,
    pub path: String,
}

pub async fn fixture(capabilities: Vec<v5::Capability>) -> Fixture {
    let path =
        std::env::temp_dir().join(format!("vnox-v5-content-{}.sqlite", uuid::Uuid::new_v4()));
    let path = path.to_str().unwrap().to_owned();
    let storage = Storage::connect_sqlite(&path).await.unwrap();
    let mut config: Config = toml::from_str(include_str!("../../../../dev/config.toml")).unwrap();
    config.gateway.message_rate_per_sec = Some(f32::MIN_POSITIVE);
    config.gateway.message_rate_burst = Some(1000);
    config.gateway.admin_account_ids = vec![ACCOUNT_ID.into()];
    config.gateway.central_account = Some(vnox_gateway::domain::config::CentralAccountConfig {
        issuer: ISSUER_ID.into(),
        public_key: hex::encode(
            ed25519_dalek::SigningKey::from_bytes(&SIGNING_SEED)
                .verifying_key()
                .to_bytes(),
        ),
    });
    let dir = std::env::temp_dir().join(format!("vnox-v5-content-id-{}", uuid::Uuid::new_v4()));
    let identity = ServerIdentity::load_or_generate(&dir).unwrap();
    let _ = std::fs::remove_dir_all(dir);
    let state = State::new(
        session::new_store(),
        channels::new_store(),
        Arc::new(storage),
        Arc::new(config),
        Arc::new(identity),
        tokio::sync::broadcast::channel(256).0,
        vnox_gateway::admin::metrics::Metrics::new(),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        None,
    );
    let sid = add_session(&state, DEVICE, "Old Name", capabilities).await;
    Fixture { state, sid, path }
}

pub async fn add_session(
    state: &State,
    device: [u8; 32],
    nickname: &str,
    capabilities: Vec<v5::Capability>,
) -> String {
    let sess = session::create(&state.sessions, hex::encode(device), nickname.into()).await;
    {
        let mut sessions = state.sessions.write().await;
        let s = sessions.get_mut(&sess.session_id).unwrap();
        s.account_id = ACCOUNT_ID.into();
        s.avatar_url = "/v1/avatars/old".into();
        s.capabilities = capabilities;
    }
    sess.session_id
}

impl Fixture {
    pub fn connect(&self) -> (JoinHandle<anyhow::Result<()>>, DuplexStream) {
        self.connect_sid(&self.sid)
    }
    pub fn connect_sid(&self, sid: &str) -> (JoinHandle<anyhow::Result<()>>, DuplexStream) {
        let (mut server, peer) = tokio::io::duplex(1_048_576);
        let state = self.state.clone();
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
        (task, peer)
    }
    pub async fn cleanup(self) {
        let path = self.path.clone();
        drop(self);
        let _ = tokio::fs::remove_file(path).await;
    }
}

pub async fn write(peer: &mut DuplexStream, request_id: u64, body: Body) {
    io::send_client_frame(
        peer,
        &ClientFrame {
            request_id,
            body: Some(body),
        },
    )
    .await
    .unwrap();
}

pub async fn read(peer: &mut DuplexStream) -> ServerFrame {
    io::read_server_frame(peer).await.unwrap()
}

pub async fn send(peer: &mut DuplexStream, request_id: u64, body: Body) -> ServerFrame {
    write(peer, request_id, body).await;
    let frame = read(peer).await;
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

pub fn error_of(frame: ServerFrame) -> v5::Error {
    let Some(v5::server_frame::Body::Error(error)) = frame.body else {
        panic!("expected top-level Error");
    };
    error
}

pub async fn make_guild(f: &Fixture, owner: &str, name: &str) -> String {
    f.state.storage.create_guild(owner, name).await.unwrap()
}

pub async fn make_role(f: &Fixture, guild: &str, name: &str, bits: u64) -> String {
    f.state
        .storage
        .create_role(guild, name, "#fff", bits, 1)
        .await
        .unwrap()
}

pub async fn make_channel(f: &Fixture, id: &str, kind: ChannelKind, guild: Option<&str>) {
    f.state
        .storage
        .create_channel(id, id, kind.as_str(), guild)
        .await
        .unwrap();
    channels::create(&f.state.channels, id, id, kind, guild.map(str::to_owned)).await;
}

pub async fn make_hook(f: &Fixture, channel: &str, guild: &str, name: &str) -> String {
    let id = uuid::Uuid::new_v4().to_string();
    let secret = vnox_gateway::webhooks::secrets::new_secret();
    let hook = Hook {
        id: id.clone(),
        channel_id: channel.into(),
        guild_id: guild.into(),
        creator_id: user_id(),
        name: name.into(),
        direction: "incoming".into(),
        provider: "generic".into(),
        endpoint: String::new(),
        token_hash: vnox_gateway::webhooks::secrets::digest(secret.as_bytes()),
        sealed_secret: Vec::new(),
        created_at: 1,
        revoked_at: None,
        suspended_reason: None,
    };
    f.state.storage.insert_hook(&hook).await.unwrap();
    id
}

pub fn profile_proof(device: &[u8; 32], name: &str, avatar: &str) -> Vec<u8> {
    use ed25519_dalek::Signer;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let claims = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "issuer": ISSUER_ID,
        "subject": ACCOUNT_ID,
        "public_key": hex::encode(device),
        "issued_at": now - 1,
        "expires_at": now + 599,
        "audience": "vnox-gateway",
        "display_name": name,
        "avatar_url": avatar,
    }))
    .unwrap();
    let mut signed = b"VNOX-CENTRAL-ACCOUNT-v1\0".to_vec();
    signed.extend_from_slice(&claims);
    let signature = ed25519_dalek::SigningKey::from_bytes(&SIGNING_SEED).sign(&signed);
    serde_json::to_vec(&serde_json::json!({
        "claims": hex::encode(claims),
        "signature": hex::encode(signature.to_bytes()),
    }))
    .unwrap()
}

pub fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbaImage::new(2, 2)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}
