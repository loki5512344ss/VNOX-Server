use super::*;
use vnox_gateway::{
    domain::session,
    handler,
    net::io,
    proto::v5::{self, server_frame},
};

#[tokio::test]
async fn real_session_loop_keeps_request_correlation_after_application_errors() {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let a = db::actor(&db::account(), 160);
    let sid = admit(&s, &a).await;
    let (mut server, mut peer) = tokio::io::duplex(256 * 1024);
    let running = s.clone();
    let running_sid = sid.clone();
    let task = tokio::spawn(async move {
        let mut rx = running.broadcast.subscribe();
        let mut sequence = 2; // Internal counter only; never part of a v5 frame.
        let result = handler::run_session(
            &mut server,
            "127.0.0.1:9".parse().unwrap(),
            &mut sequence,
            &running_sid,
            &running,
            &mut rx,
        )
        .await;
        (result, sequence)
    });
    let r = registration();
    io::send_legacy_client(&mut peer, 1, PacketId::DeviceRequest, &r.encode_to_vec())
        .await
        .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 1);
    let Some(server_frame::Body::Error(error)) = frame.body else {
        panic!("expected v5 CapabilityRequired error");
    };
    assert_eq!(
        v5::codes::error_code_or_internal(error.code),
        v5::ErrorCode::CapabilityRequired
    );
    io::send_legacy_client(
        &mut peer,
        2,
        PacketId::ClientFeatures,
        &ClientFeatures {
            node_settings: true,
            channel_structure: true,
            forums: true,
            lnex_phase1: true,
            livekit_voice_v1: false,
        }
        .encode_to_vec(),
    )
    .await
    .unwrap();
    s.sessions.write().await.get_mut(&sid).unwrap().capabilities =
        vec![v5::Capability::DeviceDelivery];
    let mut malformed = vec![10, 36];
    let id = db::account();
    malformed.extend(id.as_bytes());
    malformed.extend([18, 255]);
    io::send_legacy_client(&mut peer, 3, PacketId::DeviceRequest, &malformed)
        .await
        .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 3);
    let Some(server_frame::Body::Legacy(legacy)) = frame.body else {
        panic!("expected Legacy DeviceResult");
    };
    assert_eq!(legacy.packet_id, PacketId::DeviceResult as u32);
    let result = DeviceResult::decode(legacy.payload.as_slice()).unwrap();
    assert_eq!(result.request_id, id);
    d_err(result, 1);
    io::send_legacy_client(&mut peer, 4, PacketId::DeviceRequest, &r.encode_to_vec())
        .await
        .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 4);
    let Some(server_frame::Body::Legacy(legacy)) = frame.body else {
        panic!("expected Legacy DeviceResult");
    };
    d_ok(DeviceResult::decode(legacy.payload.as_slice()).unwrap());
    io::send_legacy_client(&mut peer, 5, PacketId::OpaqueBlobResult, &[])
        .await
        .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 5);
    let Some(server_frame::Body::Error(error)) = frame.body else {
        panic!("expected v5 Error frame");
    };
    assert_eq!(
        v5::codes::error_code_or_internal(error.code),
        v5::ErrorCode::InvalidRequest
    );
    io::send_legacy_client(
        &mut peer,
        6,
        PacketId::Ping,
        &PingPayload { timestamp: 99 }.encode_to_vec(),
    )
    .await
    .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 6);
    let Some(server_frame::Body::Pong(pong)) = frame.body else {
        panic!("expected v5 Pong frame");
    };
    assert_eq!(pong.timestamp, 99);
    assert!(
        session::get(&s.sessions, &sid)
            .await
            .unwrap()
            .client_features
            .lnex_phase1
    );
    io::send_legacy_client(&mut peer, 7, PacketId::Disconnect, &[])
        .await
        .unwrap();
    let (result, last) = task.await.unwrap();
    result.unwrap();
    assert_eq!(last, 7);
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_devices").await,
        1
    );
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn full_response_wrapper_is_bounded_even_for_a_retained_receipt() {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let a = db::actor(&db::account(), 161);
    db::register(&s.storage, &a).await;
    let sid = admit(&s, &a).await;
    let mut w = Wire::new();
    w.features(&s, &sid, true).await;
    let send = db::send(&a, 1);
    q_ok(w.queue(&s, &sid, &send, true).await);
    // Corrupt the persisted reply to make the Storage reply fit its own bound,
    // while the full result (including UUID and outer oneof) exceeds it.
    let reply = ToDeviceReply {
        body: Some(to_device_reply::Body::Send(ToDeviceSendReply {
            delivery_id: "x".repeat(1_048_550),
            ordinal: "1".into(),
        })),
    };
    assert!(reply.encoded_len() <= 1_048_576);
    let result = ToDeviceResult {
        request_id: send.request_id.clone(),
        outcome: Some(to_device_result::Outcome::Result(reply.clone())),
    };
    assert!(result.encoded_len() > 1_048_576);
    let vnox_gateway::domain::storage::Pool::Sqlite(pool) = &s.storage.pool else {
        panic!()
    };
    sqlx::query("UPDATE lnex_receipts SET result=$1 WHERE request_id=$2")
        .bind(reply.encode_to_vec())
        .bind(&send.request_id)
        .execute(pool)
        .await
        .unwrap();
    q_err(w.queue(&s, &sid, &send, true).await, 11);
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_to_device").await,
        1
    );
    assert_eq!(
        db::scalar(&s.storage, "SELECT send_count FROM lnex_accounts").await,
        1
    );
    w.ping(&s, &sid).await;
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}
