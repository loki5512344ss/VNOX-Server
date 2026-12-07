#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test fixtures use assertions and shared helpers"
)]

#[path = "../phase1_support/delivery/boundaries.rs"]
mod boundaries;
#[path = "../phase1_support/mod.rs"]
mod phase1_support;

#[path = "../phase1_support/backend/postgres.rs"]
mod postgres;

#[path = "../phase1_support/delivery/races.rs"]
mod races;

#[path = "../phase1_support/identity/validation_bounds.rs"]
mod validation_bounds;
use phase1_support::*;
use std::sync::Arc;
use tokio::sync::Barrier;
use vnox_gateway::{domain::storage::Storage, proto::*};

#[tokio::test]
async fn parallel_sends_obey_sender_pending_share() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    for _ in 0..15 {
        s.phase1_to_device(&a, &send(&b, 1)).await.unwrap();
    }
    let barrier = Arc::new(Barrier::new(4));
    let mut jobs = Vec::new();
    for _ in 0..4 {
        let db = Storage::connect_sqlite(&path).await.unwrap();
        let barrier = barrier.clone();
        let a = a.clone();
        let b = b.clone();
        jobs.push(tokio::spawn(async move {
            barrier.wait().await;
            let r = db.phase1_to_device(&a, &send(&b, 1)).await;
            close(db).await;
            r
        }));
    }
    let mut ok = 0;
    for job in jobs {
        match job.await.unwrap() {
            Ok(_) => ok += 1,
            Err(e) => assert_eq!(e.code, 9),
        }
    }
    assert_eq!(ok, 1);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_to_device").await, 16);
    cleanup(s, path).await;
}

#[tokio::test]
async fn ciphertext_batch_and_blob_boundaries() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    register(&s, &a).await;
    for size in [0, 16385] {
        assert_eq!(
            s.phase1_to_device(&a, &send(&a, size))
                .await
                .unwrap_err()
                .code,
            1
        );
    }
    for size in [1, 16384] {
        s.phase1_to_device(&a, &send(&a, size)).await.unwrap();
    }
    for size in [0, 65537] {
        assert_eq!(
            s.phase1_blob(&a, &blob("x", size)).await.unwrap_err().code,
            1
        );
    }
    for size in [1, 65536] {
        s.phase1_blob(&a, &blob("x", size)).await.unwrap();
    }
    for limit in [0, 17] {
        assert_eq!(
            s.phase1_to_device(
                &a,
                &ToDeviceRequest {
                    request_id: account(),
                    body: Some(to_device_request::Body::Pull(ToDevicePull { limit }))
                }
            )
            .await
            .unwrap_err()
            .code,
            1
        );
    }
    for count in [0, 65] {
        assert_eq!(
            s.phase1_to_device(
                &a,
                &ToDeviceRequest {
                    request_id: account(),
                    body: Some(to_device_request::Body::Ack(ToDeviceAck {
                        delivery_ids: (0..count).map(|_| account()).collect()
                    }))
                }
            )
            .await
            .unwrap_err()
            .code,
            1
        );
    }
    cleanup(s, path).await;
}
