use super::*;
use vnox_gateway::{
    handler,
    net::outbound::{MessageSink, SessionSink},
    proto::{NodeSettingsRequest, PacketId},
};

fn legacy_body(request_id: u64, id: PacketId, payload: &[u8]) -> ClientFrame {
    ClientFrame {
        request_id,
        body: Some(client_frame::Body::Legacy(v5::LegacyPacket {
            packet_id: id as u32,
            payload: payload.to_vec(),
        })),
    }
}

fn code(error: &v5::Error) -> v5::ErrorCode {
    v5::codes::error_code_or_internal(error.code)
}

async fn start_session(
    state: &State,
    sid: &str,
) -> (
    tokio::task::JoinHandle<anyhow::Result<()>>,
    tokio::io::DuplexStream,
) {
    let (mut server, peer) = tokio::io::duplex(65536);
    let state = state.clone();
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

async fn send(peer: &mut tokio::io::DuplexStream, frame: &ClientFrame) {
    io::send_client_frame(peer, frame).await.unwrap();
}

#[tokio::test]
async fn zero_request_id_gets_invalid_request() {
    let state = state().await;
    let sess = session::create(&state.sessions, "u".into(), "n".into()).await;
    let (task, mut peer) = start_session(&state, &sess.session_id).await;
    send(
        &mut peer,
        &ClientFrame {
            request_id: 0,
            body: Some(client_frame::Body::Ping(v5::Ping { timestamp: 1 })),
        },
    )
    .await;
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    let Some(server_frame::Body::Error(error)) = frame.body else {
        panic!("expected Error");
    };
    assert_eq!(frame.request_id, 0);
    assert_eq!(code(&error), v5::ErrorCode::InvalidRequest);
    drop(peer);
    let _ = task.await;
}

#[tokio::test]
async fn unknown_body_gets_not_supported_same_id_and_connection_stays_alive() {
    let state = state().await;
    let sess = session::create(&state.sessions, "u".into(), "n".into()).await;
    let (task, mut peer) = start_session(&state, &sess.session_id).await;
    // request_id=42 plus unknown oneof body field 60 (length-delimited).
    let raw = [0x08, 42, 0xE2, 0x03, 0x01, 0x00];
    write_raw(&mut peer, &raw).await;
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 42);
    let Some(server_frame::Body::Error(error)) = frame.body else {
        panic!("expected Error");
    };
    assert_eq!(code(&error), v5::ErrorCode::NotSupported);
    // Connection remains usable.
    send(
        &mut peer,
        &ClientFrame {
            request_id: 43,
            body: Some(client_frame::Body::Ping(v5::Ping { timestamp: 7 })),
        },
    )
    .await;
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 43);
    let Some(server_frame::Body::Pong(pong)) = frame.body else {
        panic!("expected Pong");
    };
    assert_eq!(pong.timestamp, 7);
    drop(peer);
    let _ = task.await;
}

#[tokio::test]
async fn feature_without_capability_gets_capability_required() {
    let state = state().await;
    let sess = session::create(&state.sessions, "u".into(), "n".into()).await;
    let (task, mut peer) = start_session(&state, &sess.session_id).await;
    let request = NodeSettingsRequest {
        request_id: "r".into(),
        update: false,
        ..Default::default()
    };
    send(
        &mut peer,
        &legacy_body(9, PacketId::NodeSettingsRequest, &request.encode_to_vec()),
    )
    .await;
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 9);
    let Some(server_frame::Body::Error(error)) = frame.body else {
        panic!("expected Error");
    };
    assert_eq!(code(&error), v5::ErrorCode::CapabilityRequired);
    drop(peer);
    let _ = task.await;
}

#[tokio::test]
async fn legacy_request_response_keeps_request_id_and_broadcast_uses_zero() {
    let state = state().await;
    let _sess = session::create(&state.sessions, "u".into(), "n".into()).await;
    let (mut server, mut peer) = tokio::io::duplex(65536);
    let mut seq = 0;
    {
        let mut sink = SessionSink::new(&mut server, &mut seq);
        sink.set_request_id(5);
        sink.send(vnox_gateway::net::outbound::ServerMessage::Pong(
            vnox_gateway::proto::PongPayload { timestamp: 3 },
        ))
        .await
        .unwrap();
    }
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 5);
    {
        let mut sink = SessionSink::new(&mut server, &mut seq);
        sink.send(vnox_gateway::net::outbound::ServerMessage::Pong(
            vnox_gateway::proto::PongPayload { timestamp: 4 },
        ))
        .await
        .unwrap();
    }
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(
        frame.request_id, 0,
        "pushes and broadcasts use request_id 0"
    );
}
