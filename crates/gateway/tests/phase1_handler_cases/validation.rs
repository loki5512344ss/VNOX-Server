use super::*;

#[tokio::test]
async fn malformed_raw_bounds_and_semantic_failures_are_correlated_and_nonfatal() {
    let (storage, path) = db::database().await;
    let state = state(storage).await;
    let a = db::actor(&db::account(), 10);
    let sid = admit(&state, &a).await;
    let mut w = Wire::new();
    w.features(&state, &sid, true).await;
    d_ok(w.device(&state, &sid, &registration(), false).await);
    for request in [
        DeviceRequest {
            request_id: db::rid(),
            body: None,
        },
        db::device(device_request::Body::Register(DeviceRegister {
            bundle: None,
        })),
        db::device(device_request::Body::Register(DeviceRegister {
            bundle: Some(DeviceBundle {
                identity_ed25519: vec![0; 31],
                identity_curve25519: vec![0; 32],
            }),
        })),
        db::device(device_request::Body::List(DeviceList {
            account_id: "bad".into(),
        })),
        db::device(device_request::Body::PublishPrekeys(DevicePublishPrekeys {
            prekeys: vec![],
        })),
        db::device(device_request::Body::ClaimPrekey(DeviceClaimPrekey {
            account_id: a.account_id.clone(),
            device_id: "bad".into(),
        })),
    ] {
        // A missing typed body cannot be sent by the v5 codec; only requests with a body
        // reach dispatch, while the storage validator still guards the internal model.
        if request.body.is_none() {
            continue;
        }
        let result = w.device(&state, &sid, &request, false).await;
        assert_eq!(result.request_id, request.request_id);
        d_err(result, 1);
    }
    for request in [
        ToDeviceRequest {
            request_id: db::rid(),
            body: Some(to_device_request::Body::Pull(ToDevicePull { limit: 0 })),
        },
        ToDeviceRequest {
            request_id: db::rid(),
            body: Some(to_device_request::Body::Ack(ToDeviceAck {
                delivery_ids: vec!["bad".into()],
            })),
        },
        ToDeviceRequest {
            request_id: db::rid(),
            body: Some(to_device_request::Body::Send(ToDeviceSend::default())),
        },
    ] {
        let result = w.queue(&state, &sid, &request, false).await;
        assert_eq!(result.request_id, request.request_id);
        q_err(result, 1);
    }
    for request in [
        OpaqueBlobRequest {
            request_id: db::rid(),
            body: Some(opaque_blob_request::Body::Put(OpaqueBlobPut::default())),
        },
        OpaqueBlobRequest {
            request_id: db::rid(),
            body: Some(opaque_blob_request::Body::Get(OpaqueBlobGet {
                key: "../private".into(),
            })),
        },
        OpaqueBlobRequest {
            request_id: db::rid(),
            body: Some(opaque_blob_request::Body::Delete(OpaqueBlobDelete {
                key: String::new(),
            })),
        },
    ] {
        let result = w.blob(&state, &sid, &request, false).await;
        assert_eq!(result.request_id, request.request_id);
        b_err(result, 1);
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
