use super::*;
use vnox_gateway::{domain::session, handler, net::io};

#[tokio::test]
async fn real_session_loop_keeps_monotonic_framing_after_application_errors() {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let a = db::actor(&db::account(), 160);
    let sid = admit(&s, &a).await;
    let (mut server, mut peer) = tokio::io::duplex(256 * 1024);
    let running = s.clone();
    let running_sid = sid.clone();
    let task = tokio::spawn(async move {
        let mut rx = running.broadcast.subscribe();
        let mut sequence = 2; // HELLO and SESSION occupied outbound 0 and 1.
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
    let mut sequence = 1; // AUTH occupied inbound 0.
    let r = registration();
    io::send_frame(
        &mut peer,
        PacketId::DeviceRequest,
        &mut sequence,
        &r.encode_to_vec(),
    )
    .await
    .unwrap();
    let (h, b) = io::read_packet(&mut peer).await.unwrap();
    assert_eq!(h.sequence, 2);
    assert_eq!(h.flags, 0);
    assert_eq!(h.packet_id, PacketId::DeviceResult as u16);
    let result = DeviceResult::decode(b.as_slice()).unwrap();
    assert_eq!(result.request_id, r.request_id);
    d_err(result, 2);
    io::send_frame(
        &mut peer,
        PacketId::ClientFeatures,
        &mut sequence,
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
    let mut malformed = vec![10, 36];
    let id = db::account();
    malformed.extend(id.as_bytes());
    malformed.extend([18, 255]);
    io::send_frame(
        &mut peer,
        PacketId::DeviceRequest,
        &mut sequence,
        &malformed,
    )
    .await
    .unwrap();
    let (h, b) = io::read_packet(&mut peer).await.unwrap();
    assert_eq!(h.sequence, 3);
    assert_eq!(h.packet_id, PacketId::DeviceResult as u16);
    let result = DeviceResult::decode(b.as_slice()).unwrap();
    assert_eq!(result.request_id, id);
    d_err(result, 1);
    io::send_frame(
        &mut peer,
        PacketId::DeviceRequest,
        &mut sequence,
        &r.encode_to_vec(),
    )
    .await
    .unwrap();
    let (h, b) = io::read_packet(&mut peer).await.unwrap();
    assert_eq!(h.sequence, 4);
    d_ok(DeviceResult::decode(b.as_slice()).unwrap());
    io::send_frame(&mut peer, PacketId::OpaqueBlobResult, &mut sequence, &[])
        .await
        .unwrap();
    let (h, b) = io::read_packet(&mut peer).await.unwrap();
    assert_eq!(h.sequence, 5);
    assert_eq!(h.packet_id, PacketId::Error as u16);
    assert_eq!(
        ErrorPayload::decode(b.as_slice()).unwrap().code,
        ErrorCode::InvalidPacket as u32
    );
    io::send_frame(
        &mut peer,
        PacketId::Ping,
        &mut sequence,
        &PingPayload { timestamp: 99 }.encode_to_vec(),
    )
    .await
    .unwrap();
    let (h, b) = io::read_packet(&mut peer).await.unwrap();
    assert_eq!(h.sequence, 6);
    assert_eq!(h.flags, 0);
    assert_eq!(h.packet_id, PacketId::Pong as u16);
    assert_eq!(PongPayload::decode(b.as_slice()).unwrap().timestamp, 99);
    assert!(
        session::get(&s.sessions, &sid)
            .await
            .unwrap()
            .client_features
            .lnex_phase1
    );
    io::send_frame(&mut peer, PacketId::Disconnect, &mut sequence, &[])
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
