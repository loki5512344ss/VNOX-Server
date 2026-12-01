use super::*;
use prost::Message;

#[tokio::test]
async fn malformed_raw_bounds_and_semantic_failures_are_correlated_and_nonfatal() {
    let (storage, path) = db::database().await;
    let state = state(storage).await;
    let a = db::actor(&db::account(), 10);
    let sid = admit(&state, &a).await;
    let mut w = Wire::new();
    w.features(&state, &sid, true).await;
    d_ok(w.device(&state, &sid, &registration(), false).await);
    for (pid, result_pid, cap) in [
        (PacketId::DeviceRequest, PacketId::DeviceResult, 32 * 1024),
        (
            PacketId::ToDeviceRequest,
            PacketId::ToDeviceResult,
            24 * 1024,
        ),
        (
            PacketId::OpaqueBlobRequest,
            PacketId::OpaqueBlobResult,
            68 * 1024,
        ),
    ] {
        let id = db::account();
        // Valid correlation followed by a truncated length-delimited body.
        let mut malformed = vec![10, 36];
        malformed.extend(id.as_bytes());
        malformed.extend([18, 127]);
        // A complete valid command plus ignored fields exceeds the *raw* bound.
        let mut oversized = match pid {
            PacketId::DeviceRequest => DeviceRequest {
                request_id: id.clone(),
                body: Some(device_request::Body::PrekeyCount(DevicePrekeyCount {})),
            }
            .encode_to_vec(),
            PacketId::ToDeviceRequest => ToDeviceRequest {
                request_id: id.clone(),
                ..pull()
            }
            .encode_to_vec(),
            _ => OpaqueBlobRequest {
                request_id: id.clone(),
                ..db::blob("bounded", 1)
            }
            .encode_to_vec(),
        };
        while oversized.len() <= cap {
            oversized.extend([0xa0, 6, 0]);
        }
        assert!(match pid {
            PacketId::DeviceRequest => DeviceRequest::decode(oversized.as_slice()).is_ok(),
            PacketId::ToDeviceRequest => ToDeviceRequest::decode(oversized.as_slice()).is_ok(),
            _ => OpaqueBlobRequest::decode(oversized.as_slice()).is_ok(),
        });
        for (bytes, expected_id) in [
            (malformed, id),
            (oversized, String::new()),
            (vec![255], String::new()),
            (vec![10, 3, b'b', b'a', b'd'], String::new()),
        ] {
            let (got, bytes) = w.call(&state, &sid, pid, &bytes, false).await;
            assert_eq!(got, result_pid);
            let (correlation, error) = match pid {
                PacketId::DeviceRequest => {
                    let r = DeviceResult::decode(bytes.as_slice()).unwrap();
                    let Some(device_result::Outcome::Error(e)) = r.outcome else {
                        panic!()
                    };
                    (r.request_id, e)
                }
                PacketId::ToDeviceRequest => {
                    let r = ToDeviceResult::decode(bytes.as_slice()).unwrap();
                    let Some(to_device_result::Outcome::Error(e)) = r.outcome else {
                        panic!()
                    };
                    (r.request_id, e)
                }
                _ => {
                    let r = OpaqueBlobResult::decode(bytes.as_slice()).unwrap();
                    let Some(opaque_blob_result::Outcome::Error(e)) = r.outcome else {
                        panic!()
                    };
                    (r.request_id, e)
                }
            };
            assert_eq!(correlation, expected_id);
            safe_error(error, 1);
            w.ping(&state, &sid).await;
        }
    }
    for body in [
        None,
        Some(device_request::Body::Register(DeviceRegister {
            bundle: None,
        })),
        Some(device_request::Body::Register(DeviceRegister {
            bundle: Some(DeviceBundle {
                identity_ed25519: vec![0; 31],
                identity_curve25519: vec![0; 32],
            }),
        })),
        Some(device_request::Body::List(DeviceList {
            account_id: "bad".into(),
        })),
        Some(device_request::Body::PublishPrekeys(DevicePublishPrekeys {
            prekeys: vec![],
        })),
        Some(device_request::Body::ClaimPrekey(DeviceClaimPrekey {
            account_id: a.account_id.clone(),
            device_id: "bad".into(),
        })),
    ] {
        d_err(
            w.device(
                &state,
                &sid,
                &DeviceRequest {
                    request_id: db::account(),
                    body,
                },
                false,
            )
            .await,
            1,
        );
    }
    for body in [
        None,
        Some(to_device_request::Body::Pull(ToDevicePull { limit: 0 })),
        Some(to_device_request::Body::Ack(ToDeviceAck {
            delivery_ids: vec!["bad".into()],
        })),
        Some(to_device_request::Body::Send(ToDeviceSend::default())),
    ] {
        q_err(
            w.queue(
                &state,
                &sid,
                &ToDeviceRequest {
                    request_id: db::account(),
                    body,
                },
                false,
            )
            .await,
            1,
        );
    }
    for body in [
        None,
        Some(opaque_blob_request::Body::Put(OpaqueBlobPut::default())),
        Some(opaque_blob_request::Body::Get(OpaqueBlobGet {
            key: "../private".into(),
        })),
        Some(opaque_blob_request::Body::Delete(OpaqueBlobDelete {
            key: String::new(),
        })),
    ] {
        b_err(
            w.blob(
                &state,
                &sid,
                &OpaqueBlobRequest {
                    request_id: db::account(),
                    body,
                },
                false,
            )
            .await,
            1,
        );
    }
    assert_eq!(
        db::scalar(&state.storage, "SELECT COUNT(*) FROM lnex_blobs").await,
        0
    );
    assert_eq!(
        db::scalar(&state.storage, "SELECT COUNT(*) FROM lnex_receipts").await,
        0
    );
    assert_eq!(
        db::scalar(&state.storage, "SELECT COUNT(*) FROM lnex_to_device").await,
        0
    );
    b_ok(
        w.blob(&state, &sid, &db::blob("still-usable", 4), false)
            .await,
    );
    drop(state);
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn session_throttle_is_once_per_request_and_storage_errors_do_not_disconnect() {
    let (storage, path) = db::database().await;
    let mut state = state(storage).await;
    state.rate_limiter = std::sync::Arc::new(vnox_gateway::domain::rate_limit::RateLimiter::new(
        f32::MIN_POSITIVE,
        2,
    ));
    let a = db::actor(&db::account(), 11);
    let sid = admit(&state, &a).await;
    let mut w = Wire::new();
    w.features(&state, &sid, true).await;
    d_ok(w.device(&state, &sid, &registration(), false).await);
    // A storage-level application failure also costs exactly one session token.
    b_err(w.blob(&state, &sid, &get("missing"), false).await, 6);
    d_err(w.device(&state, &sid, &registration(), false).await, 10);
    q_err(w.queue(&state, &sid, &db::send(&a, 1), false).await, 10);
    b_err(
        w.blob(&state, &sid, &db::blob("refused", 1), false).await,
        10,
    );
    assert_eq!(
        db::scalar(&state.storage, "SELECT COUNT(*) FROM lnex_blobs").await,
        0
    );
    w.ping(&state, &sid).await;
    drop(state);
    tokio::fs::remove_file(path).await.unwrap();
}
