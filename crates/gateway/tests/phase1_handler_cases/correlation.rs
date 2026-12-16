use super::*;

#[tokio::test]
async fn oversized_requests_echo_request_id_and_leave_state_untouched() {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let a = db::actor(&db::account(), 61);
    let sid = admit(&s, &a).await;
    let mut w = Wire::new();
    w.features(&s, &sid, true).await;
    let before = (db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_devices").await,);
    // A ListDevices body padded past the 32 KiB raw request bound must be rejected.
    let huge = db::device(device_request::Body::List(DeviceList {
        account_id: "a".repeat(40_000),
    }));
    d_err(w.device(&s, &sid, &huge, false).await, 1);
    // Oversized transfer bodies are also rejected without consuming storage state.
    let big = db::send(&a, 30_000);
    q_err(w.queue(&s, &sid, &big, false).await, 1);
    let big = db::blob("oversized", 80_000);
    b_err(w.blob(&s, &sid, &big, false).await, 1);
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_devices").await,
        before.0
    );
    for table in [
        "lnex_prekeys",
        "lnex_to_device",
        "lnex_receipts",
        "lnex_blobs",
    ] {
        assert_eq!(
            db::scalar(&s.storage, &format!("SELECT COUNT(*) FROM {table}")).await,
            0,
            "oversized request mutated {table}"
        );
    }
    w.ping(&s, &sid).await;
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn malformed_request_bodies_are_correlated_and_nonfatal() {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let a = db::actor(&db::account(), 60);
    let sid = admit(&s, &a).await;
    let mut w = Wire::new();
    w.features(&s, &sid, true).await;
    for request in [
        registration_without_bundle(),
        db::device(device_request::Body::Register(DeviceRegister {
            bundle: Some(DeviceBundle {
                identity_ed25519: vec![0; 31],
                identity_curve25519: vec![0; 32],
            }),
        })),
        db::device(device_request::Body::ClaimPrekey(DeviceClaimPrekey {
            account_id: a.account_id.clone(),
            device_id: "bad".into(),
        })),
    ] {
        let result = w.device(&s, &sid, &request, false).await;
        assert_eq!(result.request_id, request.request_id);
        d_err(result, 1);
        w.ping(&s, &sid).await;
    }
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_devices").await,
        0
    );
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}

fn registration_without_bundle() -> DeviceRequest {
    db::device(device_request::Body::Register(DeviceRegister {
        bundle: None,
    }))
}
