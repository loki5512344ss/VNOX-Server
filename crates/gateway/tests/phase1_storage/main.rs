#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test fixtures use assertions and shared helpers"
)]

#[path = "../phase1_support/identity/admission.rs"]
mod admission;

#[path = "../phase1_support/delivery/invariants.rs"]
mod invariants;
#[path = "../phase1_support/mod.rs"]
mod phase1_support;
use phase1_support::*;
use vnox_gateway::{domain::storage::Storage, proto::*};

#[tokio::test]
async fn device_owner_and_immutable_bundle() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    register(&s, &a).await;
    register(&s, &a).await;
    let b = actor(&account(), 1);
    let r = device(device_request::Body::Register(DeviceRegister {
        bundle: Some(DeviceBundle {
            identity_ed25519: vec![1; 32],
            identity_curve25519: vec![2; 32],
        }),
    }));
    assert_eq!(s.phase1_device(&b, &r).await.unwrap_err().code, 5);
    let mut r = r;
    if let Some(device_request::Body::Register(v)) = &mut r.body {
        v.bundle.as_mut().unwrap().identity_curve25519[0] = 3;
    }
    assert_eq!(s.phase1_device(&a, &r).await.unwrap_err().code, 7);
    assert_eq!(
        s.phase1_device(&actor(&a.account_id, 2), &claim(&a))
            .await
            .unwrap_err()
            .code,
        4
    );
    cleanup(s, path).await;
}

#[tokio::test]
async fn public_directory_and_atomic_prekey_claim() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    publish(&s, &b, 1, 3).await;
    let r = claim(&b);
    let reply = s.phase1_device(&a, &r).await.unwrap();
    assert_eq!(reply, s.phase1_device(&a, &r).await.unwrap());
    if let Some(device_reply::Body::ClaimPrekey(v)) = reply.body {
        assert_eq!(v.prekey.unwrap().key_id, "1");
    } else {
        panic!();
    }
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_prekeys").await, 2);
    let mut changed = r.clone();
    if let Some(device_request::Body::ClaimPrekey(v)) = &mut changed.body {
        v.device_id = a.device_id.clone();
        v.account_id = a.account_id.clone();
    }
    assert_eq!(s.phase1_device(&a, &changed).await.unwrap_err().code, 7);
    let mut unknown = r.clone();
    if let Some(device_request::Body::ClaimPrekey(v)) = &mut unknown.body {
        v.device_id = "f".repeat(64);
    }
    assert_eq!(s.phase1_device(&a, &unknown).await.unwrap_err().code, 7);
    cleanup(s, path).await;
}

#[tokio::test]
async fn queue_retry_ack_and_reopen() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    let r = send(&b, 16_384);
    let original = s.phase1_to_device(&a, &r).await.unwrap();
    close(s).await;
    let s = Storage::connect_sqlite(&path).await.unwrap();
    let items = pull(&s, &b).await.messages;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].sender_account_id, a.account_id);
    assert_eq!(items[0].sender_device_id, a.device_id);
    assert_eq!(items[0].sender_key, vec![2; 32]);
    assert_eq!(ack(&s, &a, &items[0].delivery_id).await, 0);
    let b2 = actor(&b.account_id, 3);
    register(&s, &b2).await;
    assert_eq!(ack(&s, &b2, &items[0].delivery_id).await, 0);
    assert_eq!(ack(&s, &b, &items[0].delivery_id).await, 1);
    assert_eq!(s.phase1_to_device(&a, &r).await.unwrap(), original);
    assert!(pull(&s, &b).await.messages.is_empty());
    close(s).await;
    let s = Storage::connect_sqlite(&path).await.unwrap();
    s.migrate_phase1().await.unwrap();
    cleanup(s, path).await;
}

#[tokio::test]
async fn private_device_blobs_overwrite_missing_and_reopen() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&a.account_id, 2);
    register(&s, &a).await;
    register(&s, &b).await;
    s.phase1_blob(&a, &blob("x", 65536)).await.unwrap();
    s.phase1_blob(&a, &blob("x", 1)).await.unwrap();
    let get = OpaqueBlobRequest {
        request_id: account(),
        body: Some(opaque_blob_request::Body::Get(OpaqueBlobGet {
            key: "x".into(),
        })),
    };
    assert_eq!(s.phase1_blob(&b, &get).await.unwrap_err().code, 6);
    close(s).await;
    let s = Storage::connect_sqlite(&path).await.unwrap();
    assert!(s.phase1_blob(&a, &get).await.is_ok());
    cleanup(s, path).await;
}

#[tokio::test]
async fn target_hour_budget_is_shared_across_claimant_devices() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let a2 = actor(&a.account_id, 2);
    let b = actor(&account(), 3);
    for actor in [&a, &a2, &b] {
        register(&s, actor).await;
    }
    publish(&s, &b, 1, 100).await;
    s.phase1_device(&a, &claim(&b)).await.unwrap();
    s.phase1_device(&a2, &claim(&b)).await.unwrap();
    assert_eq!(s.phase1_device(&a, &claim(&b)).await.unwrap_err().code, 10);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_prekeys").await, 98);
    assert_eq!(
        scalar(&s, "SELECT SUM(claim_count) FROM lnex_accounts").await,
        2
    );
    cleanup(s, path).await;
}

#[tokio::test]
async fn sender_account_pending_share_is_fair() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let a2 = actor(&a.account_id, 2);
    let b = actor(&account(), 3);
    for actor in [&a, &a2, &b] {
        register(&s, actor).await;
    }
    let retry = send(&b, 16384);
    let original = s.phase1_to_device(&a, &retry).await.unwrap();
    for n in 1..16 {
        s.phase1_to_device(if n % 2 == 0 { &a } else { &a2 }, &send(&b, 16384))
            .await
            .unwrap();
    }
    assert_eq!(
        s.phase1_to_device(&a, &send(&b, 1)).await.unwrap_err().code,
        9
    );
    assert_eq!(s.phase1_to_device(&a, &retry).await.unwrap(), original);
    let c = actor(&account(), 4);
    register(&s, &c).await;
    s.phase1_to_device(&c, &send(&b, 1)).await.unwrap();
    let msg = pull(&s, &b).await.messages.remove(0);
    ack(&s, &b, &msg.delivery_id).await;
    s.phase1_to_device(&a, &send(&b, 1)).await.unwrap();
    assert_eq!(
        scalar(
            &s,
            &format!(
                "SELECT send_count FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        17
    );
    cleanup(s, path).await;
}

#[tokio::test]
async fn unknown_targets_do_not_allocate_budget_rows() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    register(&s, &a).await;
    for n in 2..20 {
        assert_eq!(
            s.phase1_device(&a, &claim(&actor(&account(), n)))
                .await
                .unwrap_err()
                .code,
            6
        );
    }
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_accounts").await, 1);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_receipts").await, 0);
    cleanup(s, path).await;
}
