#![allow(dead_code)]
#![allow(clippy::unwrap_used, clippy::panic)]
use prost::Message;
use std::sync::{Arc, atomic::AtomicUsize};
use tokio::io::DuplexStream;
use vnox_gateway::{
    bootstrap::server_identity::ServerIdentity,
    domain::{channels, config::Config, session, storage::Storage},
    handler::{self, Ctx},
    net::{io, state::State},
    proto::*,
};
#[path = "../phase1_support/mod.rs"]
pub mod db;

pub async fn state(storage: Storage) -> State {
    let mut config: Config = toml::from_str(include_str!("../../../dev/config.toml")).unwrap();
    config.gateway.message_rate_per_sec = Some(f32::MIN_POSITIVE);
    config.gateway.message_rate_burst = Some(1000);
    let dir = format!("/tmp/opencode/phase1-identity-{}", db::account());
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

pub async fn admit(
    state: &State,
    a: &vnox_gateway::domain::storage::phase1::Phase1Actor,
) -> String {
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
    expected: u32,
}
impl Wire {
    pub fn new() -> Self {
        let (server, peer) = tokio::io::duplex(2 * 1_048_576);
        Self {
            server,
            peer,
            seq: 2,
            expected: 2,
        }
    }
    pub async fn features(&mut self, state: &State, sid: &str, enabled: bool) {
        handler::dispatch(
            &mut Ctx {
                stream: &mut self.server,
                seq: &mut self.seq,
                state,
            },
            sid,
            PacketId::ClientFeatures,
            &ClientFeatures {
                node_settings: true,
                channel_structure: true,
                forums: true,
                lnex_phase1: enabled,
            }
            .encode_to_vec(),
            "127.0.0.1:9".parse().unwrap(),
        )
        .await
        .unwrap();
    }
    pub async fn call(
        &mut self,
        state: &State,
        sid: &str,
        pid: PacketId,
        bytes: &[u8],
        dispatch: bool,
    ) -> (PacketId, Vec<u8>) {
        let mut ctx = Ctx {
            stream: &mut self.server,
            seq: &mut self.seq,
            state,
        };
        if dispatch {
            handler::dispatch(&mut ctx, sid, pid, bytes, "127.0.0.1:9".parse().unwrap())
                .await
                .unwrap();
        } else {
            handler::phase1::handle(&mut ctx, sid, pid, bytes)
                .await
                .unwrap();
        }
        let response = self.receive().await;
        assert_eq!(self.seq, self.expected, "one response per command");
        response
    }
    pub async fn dispatch_only(&mut self, state: &State, sid: &str, pid: PacketId, bytes: &[u8]) {
        handler::dispatch(
            &mut Ctx {
                stream: &mut self.server,
                seq: &mut self.seq,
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
    pub async fn receive(&mut self) -> (PacketId, Vec<u8>) {
        let (header, payload) = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            io::read_packet(&mut self.peer),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(PacketHeader::SIZE, 12);
        assert_eq!(header.flags, 0);
        assert_eq!(header.sequence, self.expected);
        self.expected += 1;
        assert!(self.seq >= self.expected);
        assert_eq!(
            usize::try_from(header.payload_length).unwrap(),
            payload.len()
        );
        assert!(payload.len() <= 1_048_576);
        (PacketId::from_u16(header.packet_id).unwrap(), payload)
    }
    pub async fn device(
        &mut self,
        s: &State,
        sid: &str,
        r: &DeviceRequest,
        dispatch: bool,
    ) -> DeviceResult {
        let (id, b) = self
            .call(
                s,
                sid,
                PacketId::DeviceRequest,
                &r.encode_to_vec(),
                dispatch,
            )
            .await;
        assert_eq!(id, PacketId::DeviceResult);
        let result = DeviceResult::decode(b.as_slice()).unwrap();
        assert_eq!(result.request_id, r.request_id);
        assert!(result.outcome.is_some());
        result
    }
    pub async fn queue(
        &mut self,
        s: &State,
        sid: &str,
        r: &ToDeviceRequest,
        dispatch: bool,
    ) -> ToDeviceResult {
        let (id, b) = self
            .call(
                s,
                sid,
                PacketId::ToDeviceRequest,
                &r.encode_to_vec(),
                dispatch,
            )
            .await;
        assert_eq!(id, PacketId::ToDeviceResult);
        let result = ToDeviceResult::decode(b.as_slice()).unwrap();
        assert_eq!(result.request_id, r.request_id);
        assert!(result.outcome.is_some());
        result
    }
    pub async fn blob(
        &mut self,
        s: &State,
        sid: &str,
        r: &OpaqueBlobRequest,
        dispatch: bool,
    ) -> OpaqueBlobResult {
        let (id, b) = self
            .call(
                s,
                sid,
                PacketId::OpaqueBlobRequest,
                &r.encode_to_vec(),
                dispatch,
            )
            .await;
        assert_eq!(id, PacketId::OpaqueBlobResult);
        let result = OpaqueBlobResult::decode(b.as_slice()).unwrap();
        assert_eq!(result.request_id, r.request_id);
        assert!(result.outcome.is_some());
        result
    }
    pub async fn ping(&mut self, s: &State, sid: &str) {
        let (id, b) = self
            .call(
                s,
                sid,
                PacketId::Ping,
                &PingPayload { timestamp: 42 }.encode_to_vec(),
                true,
            )
            .await;
        assert_eq!(id, PacketId::Pong);
        assert_eq!(PongPayload::decode(b.as_slice()).unwrap().timestamp, 42);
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
        request_id: db::account(),
        body: Some(to_device_request::Body::Pull(ToDevicePull { limit: 16 })),
    }
}
pub fn ack(ids: Vec<String>) -> ToDeviceRequest {
    ToDeviceRequest {
        request_id: db::account(),
        body: Some(to_device_request::Body::Ack(ToDeviceAck {
            delivery_ids: ids,
        })),
    }
}
pub fn get(key: &str) -> OpaqueBlobRequest {
    OpaqueBlobRequest {
        request_id: db::account(),
        body: Some(opaque_blob_request::Body::Get(OpaqueBlobGet {
            key: key.into(),
        })),
    }
}
pub fn delete(key: &str) -> OpaqueBlobRequest {
    OpaqueBlobRequest {
        request_id: db::account(),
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
pub fn safe_error(e: Phase1Error, code: i32) {
    assert_eq!(e.code, code, "{e:?}");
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
