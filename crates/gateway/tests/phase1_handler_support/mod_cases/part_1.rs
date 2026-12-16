use prost::Message;
use std::sync::{Arc, atomic::AtomicUsize};
use tokio::io::DuplexStream;
use vnox_gateway::{
    bootstrap::server_identity::ServerIdentity,
    domain::{channels, config::Config, session, storage::Storage},
    handler::{self, Ctx},
    net::{io, outbound::SessionSink, state::State},
    proto::*,
};
pub use vnox_gateway::domain::storage::phase1::*;
#[path = "../../phase1_support/mod.rs"]
pub mod db;
pub async fn state(storage: Storage) -> State {
    let mut config: Config = toml::from_str(include_str!("../../../../../dev/config.toml")).unwrap();
    config.gateway.message_rate_per_sec = Some(f32::MIN_POSITIVE);
    config.gateway.message_rate_burst = Some(1000);
    let dir = format!("{}/phase1-identity-{}", std::env::temp_dir().display(), db::account());
    let identity = ServerIdentity::load_or_generate(std::path::Path::new(&dir)).unwrap();
    tokio::fs::remove_dir_all(dir).await.unwrap();
    State::new(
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
    )
}
pub async fn admit(state: &State, a: &Phase1Actor) -> String {
    let s = session::create(&state.sessions, a.device_id.clone(), "fixture".into()).await;
    state
        .sessions
        .write()
        .await
        .get_mut(&s.session_id)
        .unwrap()
        .account_id = a.account_id.clone();
    s.session_id
}

pub async fn close_state(s: State) {
    let storage = Arc::clone(&s.storage);
    drop(s);
    let storage = Arc::try_unwrap(storage)
        .unwrap_or_else(|_| panic!("all Storage handles must close before reopen"));
    db::close(storage).await;
}

pub struct Wire {
    server: DuplexStream,
    peer: DuplexStream,
    seq: u32,
}
impl Wire {
    pub fn new() -> Self {
        let (server, peer) = tokio::io::duplex(2 * 1_048_576);
        Self {
            server,
            peer,
            seq: 2,
        }
    }
    pub async fn features(&mut self, state: &State, sid: &str, enabled: bool) {
        // v5 negotiates capabilities during the handshake; emulate that on the fixture.
        if let Some(session) = state.sessions.write().await.get_mut(sid) {
            session.capabilities = vec![
                v5::Capability::LiveProfiles,
                v5::Capability::NodeSettings,
                v5::Capability::ChannelStructure,
                v5::Capability::Forums,
            ];
            if enabled {
                session.capabilities.push(v5::Capability::DeviceDelivery);
            }
        }
        self.dispatch_legacy(
            state,
            sid,
            PacketId::ClientFeatures,
            &ClientFeatures {
                node_settings: true,
                channel_structure: true,
                forums: true,
                lnex_phase1: enabled,
                livekit_voice_v1: false,
            }
            .encode_to_vec(),
        )
        .await;
    }
    pub async fn dispatch_legacy(&mut self, state: &State, sid: &str, pid: PacketId, bytes: &[u8]) {
        let mut outbound = SessionSink::new(&mut self.server, &mut self.seq);
        outbound.set_request_id(1);
        handler::dispatch(
            &mut Ctx {
                outbound: &mut outbound,
                state,
            },
            sid,
            pid,
            bytes,
            "127.0.0.1:9".parse().unwrap(),
        )
        .await
        .unwrap();
    }
    pub async fn call_v5(
        &mut self,
        state: &State,
        sid: &str,
        frame: v5::ClientFrame,
    ) -> v5::ServerFrame {
        let request_id = frame.request_id;
        let Some(body) = frame.body else {
            panic!("test frame body");
        };
        let mut outbound = SessionSink::new(&mut self.server, &mut self.seq);
        outbound.set_request_id(request_id);
        let mut ctx = Ctx {
            outbound: &mut outbound,
            state,
        };
        if vnox_gateway::handler::devices::handles(&body) {
            vnox_gateway::handler::devices::handle(&mut ctx, sid, request_id, body)
                .await
                .unwrap();
        } else if vnox_gateway::handler::chat::handles(&body) {
            vnox_gateway::handler::chat::handle(
                &mut ctx,
                sid,
                body,
                "127.0.0.1:9".parse().unwrap(),
            )
            .await
            .unwrap();
        } else {
            match body {
                v5::client_frame::Body::BindInvite(request) => {
                    vnox_gateway::handler::central::handle(&mut ctx, request_id, request)
                        .await
                        .unwrap();
                }
                v5::client_frame::Body::GetMediaSession(request) => {
                    vnox_gateway::media::livekit::handle(&mut ctx, sid, request_id, request)
                        .await
                        .unwrap();
                }
                other => panic!("unsupported test frame: {other:?}"),
            }
        }
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            io::read_server_frame(&mut self.peer),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(response.request_id, request_id);
        response
    }
    pub async fn device(
        &mut self,
        s: &State,
        sid: &str,
        r: &DeviceRequest,
        _dispatch: bool,
    ) -> DeviceResult {
        let frame_id = frame_request_id(&r.request_id);
        let frame = client_frame(frame_id, device_body(r));
        let response = self.call_v5(s, sid, frame).await;
        into_device_result(r, response)
    }
    pub async fn queue(
        &mut self,
        s: &State,
        sid: &str,
        r: &ToDeviceRequest,
        _dispatch: bool,
    ) -> ToDeviceResult {
        let frame_id = frame_request_id(&r.request_id);
        let frame = client_frame(frame_id, queue_body(r));
        let response = self.call_v5(s, sid, frame).await;
        into_queue_result(r, response)
    }
    pub async fn blob(
        &mut self,
        s: &State,
        sid: &str,
        r: &OpaqueBlobRequest,
        _dispatch: bool,
    ) -> OpaqueBlobResult {
        let frame_id = frame_request_id(&r.request_id);
        let frame = client_frame(frame_id, blob_body(r));
        let response = self.call_v5(s, sid, frame).await;
        into_blob_result(r, response)
    }
    pub async fn ping(&mut self, s: &State, sid: &str) {
        self.dispatch_legacy(
            s,
            sid,
            PacketId::Ping,
            &PingPayload { timestamp: 42 }.encode_to_vec(),
        )
        .await;
        let frame = io::read_server_frame(&mut self.peer).await.unwrap();
        let Some(v5::server_frame::Body::Pong(pong)) = frame.body else {
            panic!("expected Pong");
        };
        assert_eq!(pong.timestamp, 42);
    }
}
pub fn registration() -> DeviceRequest {
    db::device(device_request::Body::Register(DeviceRegister {
        bundle: Some(DeviceBundle {
            identity_ed25519: vec![1; 32],
            identity_curve25519: vec![2; 32],
        }),
    }))
}
pub fn pull() -> ToDeviceRequest {
    ToDeviceRequest {
        request_id: db::rid(),
        body: Some(to_device_request::Body::Pull(ToDevicePull { limit: 16 })),
    }
}
pub fn ack(ids: Vec<String>) -> ToDeviceRequest {
    ToDeviceRequest {
        request_id: db::rid(),
        body: Some(to_device_request::Body::Ack(ToDeviceAck {
            delivery_ids: ids,
        })),
    }
}
pub fn get(key: &str) -> OpaqueBlobRequest {
    OpaqueBlobRequest {
        request_id: db::rid(),
        body: Some(opaque_blob_request::Body::Get(OpaqueBlobGet {
            key: key.into(),
        })),
    }
}
pub fn delete(key: &str) -> OpaqueBlobRequest {
    OpaqueBlobRequest {
        request_id: db::rid(),
        body: Some(opaque_blob_request::Body::Delete(OpaqueBlobDelete {
            key: key.into(),
        })),
    }
}
pub fn d_ok(r: DeviceResult) -> device_reply::Body {
    match r.outcome.unwrap() {
        device_result::Outcome::Result(r) => r.body.unwrap(),
        other => panic!("{other:?}"),
    }
}
pub fn q_ok(r: ToDeviceResult) -> to_device_reply::Body {
    match r.outcome.unwrap() {
        to_device_result::Outcome::Result(r) => r.body.unwrap(),
        other => panic!("{other:?}"),
    }
}
pub fn b_ok(r: OpaqueBlobResult) -> opaque_blob_reply::Body {
    match r.outcome.unwrap() {
        opaque_blob_result::Outcome::Result(r) => r.body.unwrap(),
        other => panic!("{other:?}"),
    }
}
pub fn safe_error(e: StorageError, code: i32) {
    assert_eq!(
        v5::codes::error_code_or_internal(e.code),
        v5::codes::from_phase1(code),
        "{e:?}"
    );
    assert!(!e.message.is_empty());
    assert!(e.message.is_ascii() && e.message.len() <= 160);
    assert!(!e.message.contains("SQL") && !e.message.contains("sqlite"));
}
pub fn d_err(r: DeviceResult, code: i32) {
    match r.outcome.unwrap() {
        device_result::Outcome::Error(e) => safe_error(e, code),
        other => panic!("{other:?}"),
    }
}
pub fn q_err(r: ToDeviceResult, code: i32) {
    match r.outcome.unwrap() {
        to_device_result::Outcome::Error(e) => safe_error(e, code),
        other => panic!("{other:?}"),
    }
}
pub fn b_err(r: OpaqueBlobResult, code: i32) {
    match r.outcome.unwrap() {
        opaque_blob_result::Outcome::Error(e) => safe_error(e, code),
        other => panic!("{other:?}"),
    }
}
