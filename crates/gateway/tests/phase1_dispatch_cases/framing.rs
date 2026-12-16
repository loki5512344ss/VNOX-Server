use super::*;
use vnox_gateway::{
    handler,
    net::io,
    proto::v5::{self, ClientFrame, client_frame, server_frame},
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
    io::send_client_frame(
        &mut peer,
        &ClientFrame {
            request_id: 1,
            body: Some(client_frame::Body::RegisterDevice(v5::RegisterDevice {
                bundle: Some(v5::DeviceBundle {
                    identity_ed25519: vec![1; 32],
                    identity_curve25519: vec![2; 32],
                }),
            })),
        },
    )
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
    s.sessions.write().await.get_mut(&sid).unwrap().capabilities =
        vec![v5::Capability::DeviceDelivery];
    io::send_client_frame(
        &mut peer,
        &ClientFrame {
            request_id: 3,
            body: Some(client_frame::Body::RegisterDevice(v5::RegisterDevice {
                bundle: Some(v5::DeviceBundle {
                    identity_ed25519: vec![1; 31],
                    identity_curve25519: vec![2; 32],
                }),
            })),
        },
    )
    .await
    .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 3);
    let Some(server_frame::Body::Error(error)) = frame.body else {
        panic!("expected v5 InvalidRequest error");
    };
    assert_eq!(
        v5::codes::error_code_or_internal(error.code),
        v5::ErrorCode::InvalidRequest
    );
    let frame_id = frame_request_id(&r.request_id);
    io::send_client_frame(
        &mut peer,
        &ClientFrame {
            request_id: frame_id,
            body: Some(client_frame::Body::RegisterDevice(v5::RegisterDevice {
                bundle: Some(v5::DeviceBundle {
                    identity_ed25519: vec![1; 32],
                    identity_curve25519: vec![2; 32],
                }),
            })),
        },
    )
    .await
    .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, frame_id);
    assert!(matches!(
        frame.body,
        Some(server_frame::Body::RegisterDeviceResult(_))
    ));
    // Removed legacy result/request packet ids answer NOT_SUPPORTED without closing.
    io::send_client_frame(
        &mut peer,
        &ClientFrame {
            request_id: 5,
            body: Some(client_frame::Body::Legacy(v5::LegacyPacket {
                packet_id: 0x0251,
                payload: vec![],
            })),
        },
    )
    .await
    .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 5);
    let Some(server_frame::Body::Error(error)) = frame.body else {
        panic!("expected NotSupported for legacy result packet");
    };
    assert_eq!(
        v5::codes::error_code_or_internal(error.code),
        v5::ErrorCode::NotSupported
    );
    io::send_client_frame(
        &mut peer,
        &ClientFrame {
            request_id: 6,
            body: Some(client_frame::Body::Ping(v5::Ping { timestamp: 99 })),
        },
    )
    .await
    .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 6);
    let Some(server_frame::Body::Pong(pong)) = frame.body else {
        panic!("expected v5 Pong frame");
    };
    assert_eq!(pong.timestamp, 99);
    io::send_client_frame(
        &mut peer,
        &ClientFrame {
            request_id: 7,
            body: Some(client_frame::Body::Disconnect(v5::Disconnect {
                reason: "bye".into(),
            })),
        },
    )
    .await
    .unwrap();
    let (result, last) = task.await.unwrap();
    result.unwrap();
    assert!(last >= 7);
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
    // while the full response (including request id and outer oneof) exceeds it.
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
