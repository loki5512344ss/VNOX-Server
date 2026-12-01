use super::*;

#[tokio::test]
async fn public_lists_sort_and_prekeys_exhaust_then_refill_monotonically() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let owner = account();
    let b = actor(&owner, 3);
    let b2 = actor(&owner, 2);
    for a in [&a, &b, &b2] {
        register(&s, a).await;
    }
    let list = |account_id: String| device(device_request::Body::List(DeviceList { account_id }));
    assert_eq!(
        s.phase1_device(&a, &list(account())).await.unwrap().body,
        Some(device_reply::Body::List(DeviceListReply {
            devices: vec![]
        }))
    );
    if let Some(device_reply::Body::List(v)) = s.phase1_device(&a, &list(owner)).await.unwrap().body
    {
        assert_eq!(
            v.devices
                .iter()
                .map(|d| d.device_id.clone())
                .collect::<Vec<_>>(),
            vec![b2.device_id.clone(), b.device_id.clone()]
        );
    } else {
        panic!();
    }
    publish(&s, &b, 1, 2).await;
    for expected in ["1", "2"] {
        if let Some(device_reply::Body::ClaimPrekey(v)) =
            s.phase1_device(&a, &claim(&b)).await.unwrap().body
        {
            assert_eq!(v.prekey.unwrap().key_id, expected);
        } else {
            panic!();
        }
    }
    // Empty pool wins before the now-exhausted target-hour budget and spends nothing.
    assert_eq!(s.phase1_device(&a, &claim(&b)).await.unwrap_err().code, 8);
    let count = device(device_request::Body::PrekeyCount(DevicePrekeyCount {}));
    assert_eq!(
        s.phase1_device(&b, &count).await.unwrap().body,
        Some(device_reply::Body::PrekeyCount(DevicePrekeyCountReply {
            available: 0
        }))
    );
    publish(&s, &b, 3, 100).await;
    assert_eq!(
        s.phase1_device(&b, &count).await.unwrap().body,
        Some(device_reply::Body::PrekeyCount(DevicePrekeyCountReply {
            available: 100
        }))
    );
    let foreign = actor(&account(), 3);
    assert_eq!(s.phase1_device(&foreign, &count).await.unwrap_err().code, 5);
    cleanup(s, path).await;
}

#[tokio::test]
async fn newly_visible_target_cannot_bypass_the_resolved_lock_set() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    let target = actor(&b.account_id, 3);
    register(&s, &a).await;
    register(&s, &b).await;
    // Emulate PostgreSQL READ COMMITTED visibility changing between target resolution and lock acquisition.
    // SQLite's BEGIN IMMEDIATE normally rules this out; the trigger makes the guard observable here.
    sql(&s,&format!("CREATE TRIGGER late_target AFTER UPDATE ON lnex_accounts WHEN NEW.account_id='{}' BEGIN INSERT OR IGNORE INTO lnex_devices(device_id,account_id,identity_ed25519,identity_curve25519) VALUES('{}','{}',zeroblob(32),zeroblob(32)); END",a.account_id,target.device_id,target.account_id)).await;
    assert_eq!(
        s.phase1_to_device(&a, &send(&target, 1))
            .await
            .unwrap_err()
            .code,
        6
    );
    assert_eq!(
        s.phase1_device(&a, &claim(&target)).await.unwrap_err().code,
        6
    );
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_to_device").await, 0);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_devices").await, 2);
    sql(&s, "DROP TRIGGER late_target").await;
    cleanup(s, path).await;
}

#[tokio::test]
async fn migrations_preserve_legacy_and_durable_rows_without_private_state() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    publish(&s, &b, 1, 5).await;
    sql(
        &s,
        "INSERT INTO users(pubkey,nickname,first_seen) VALUES('legacy-user','unchanged',123)",
    )
    .await;
    let c = claim(&b);
    let reply = s.phase1_device(&a, &c).await.unwrap();
    s.phase1_to_device(&a, &send(&b, 1)).await.unwrap();
    s.phase1_blob(&a, &blob("persist", 1)).await.unwrap();
    for _ in 0..2 {
        s.migrate_phase1().await.unwrap();
    }
    close(s).await;
    for _ in 0..2 {
        let s = Storage::connect_sqlite(&path).await.unwrap();
        assert_eq!(scalar(&s,"SELECT COUNT(*) FROM users WHERE pubkey='legacy-user' AND nickname='unchanged' AND first_seen=123").await,1);
        assert_eq!(
            scalar(&s, "SELECT SUM(claim_count) FROM lnex_accounts").await,
            1
        );
        assert_eq!(
            scalar(&s, "SELECT SUM(send_count) FROM lnex_accounts").await,
            1
        );
        assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_to_device").await, 1);
        assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_blobs").await, 1);
        assert_eq!(s.phase1_device(&a, &c).await.unwrap(), reply);
        assert_eq!(
            scalar(
                &s,
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name LIKE 'lnex_%'"
            )
            .await,
            6
        );
        assert_eq!(scalar(&s,"SELECT COUNT(*) FROM sqlite_master WHERE name LIKE 'lnex_%' AND (lower(sql) LIKE '%plaintext%' OR lower(sql) LIKE '%pickle%' OR lower(sql) LIKE '%olm_sessions%' OR lower(sql) LIKE '%megolm%')").await,0);
        close(s).await;
    }
    let s = Storage::connect_sqlite(&path).await.unwrap();
    cleanup(s, path).await;
}

#[tokio::test]
async fn idempotent_account_column_upgrade_keeps_existing_rows() {
    let path = format!(
        "/tmp/opencode/phase1-upgrade-{}.sqlite",
        uuid::Uuid::new_v4()
    );
    let p = sqlx::SqlitePool::connect(&format!("sqlite://{path}?mode=rwc"))
        .await
        .unwrap();
    sqlx::query("CREATE TABLE lnex_accounts(account_id TEXT PRIMARY KEY)")
        .execute(&p)
        .await
        .unwrap();
    let owner = account();
    sqlx::query("INSERT INTO lnex_accounts(account_id) VALUES($1)")
        .bind(&owner)
        .execute(&p)
        .await
        .unwrap();
    p.close().await;
    let s = Storage::connect_sqlite(&path).await.unwrap();
    let a = actor(&owner, 1);
    register(&s, &a).await;
    assert_eq!(
        scalar(
            &s,
            "SELECT budget_clock_ms+mutation_window+claim_count+send_count FROM lnex_accounts"
        )
        .await,
        0
    );
    s.migrate_phase1().await.unwrap();
    cleanup(s, path).await;
}

#[tokio::test]
async fn exhausted_prekeys_and_invalid_requests_leave_no_charge() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    assert_eq!(s.phase1_device(&a, &claim(&b)).await.unwrap_err().code, 8);
    assert_eq!(
        s.phase1_to_device(&a, &send(&actor(&account(), 3), 1))
            .await
            .unwrap_err()
            .code,
        6
    );
    assert_eq!(
        s.phase1_to_device(
            &a,
            &ToDeviceRequest {
                request_id: account(),
                body: None
            }
        )
        .await
        .unwrap_err()
        .code,
        1
    );
    assert_eq!(
        scalar(
            &s,
            "SELECT SUM(budget_clock_ms+mutation_window+claim_count+send_count) FROM lnex_accounts"
        )
        .await,
        0
    );
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_receipts").await, 0);
    assert_eq!(
        scalar(&s, "SELECT SUM(next_ordinal) FROM lnex_devices").await,
        2
    );
    cleanup(s, path).await;
}

#[tokio::test]
async fn cleanup_keeps_every_current_hour_claim_relationship() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    publish(&s, &b, 1, 100).await;
    sql(&s,&format!("UPDATE lnex_accounts SET budget_clock_ms=2000000100000,mutation_window=3333333 WHERE account_id='{}'",a.account_id)).await;
    let c = claim(&b);
    s.phase1_device(&a, &c).await.unwrap();
    s.phase1_device(&a, &claim(&b)).await.unwrap();
    let r = send(&b, 1);
    s.phase1_to_device(&a, &r).await.unwrap();
    // Expired eligible receipts at the retention boundary are reclaimed, current-hour claims survive.
    sql(&s,&format!("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<4093) INSERT INTO lnex_receipts SELECT actor_account_id,actor_device_id,kind,printf('00000000-0000-4000-8000-%012x',x),body_hash,result,1999395300000,target_device_id,555387 FROM lnex_receipts,n WHERE kind='send' AND request_id='{}'",r.request_id)).await;
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_receipts").await, 4096);
    s.phase1_to_device(&a, &send(&b, 1)).await.unwrap();
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_receipts").await, 4);
    assert_eq!(
        scalar(
            &s,
            "SELECT COUNT(*) FROM lnex_receipts WHERE kind='claim_prekey' AND charged_hour=555555"
        )
        .await,
        2
    );
    assert_eq!(s.phase1_device(&a, &claim(&b)).await.unwrap_err().code, 10);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_prekeys").await, 98);
    cleanup(s, path).await;
}

#[tokio::test]
async fn blob_failed_growth_preserves_old_value_and_delete_missing_is_idempotent() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&a.account_id, 2);
    let c = actor(&account(), 3);
    for a in [&a, &b, &c] {
        register(&s, a).await;
    }
    for key in 0..15 {
        s.phase1_blob(&a, &blob(&format!("k{key}"), 65536))
            .await
            .unwrap();
    }
    s.phase1_blob(&a, &blob("grow", 1)).await.unwrap();
    s.phase1_blob(&a, &blob("rest", 65535)).await.unwrap();
    assert_eq!(
        s.phase1_blob(&a, &blob("grow", 2)).await.unwrap_err().code,
        9
    );
    let get = OpaqueBlobRequest {
        request_id: account(),
        body: Some(opaque_blob_request::Body::Get(OpaqueBlobGet {
            key: "grow".into(),
        })),
    };
    if let Some(opaque_blob_reply::Body::Get(reply)) = s.phase1_blob(&a, &get).await.unwrap().body {
        assert_eq!(reply.ciphertext, vec![9]);
    } else {
        panic!();
    }
    for other in [&b, &c] {
        s.phase1_blob(other, &blob("grow", 2)).await.unwrap();
    }
    let delete = OpaqueBlobRequest {
        request_id: account(),
        body: Some(opaque_blob_request::Body::Delete(OpaqueBlobDelete {
            key: "grow".into(),
        })),
    };
    for removed in [true, false] {
        assert_eq!(
            s.phase1_blob(&a, &delete).await.unwrap().body,
            Some(opaque_blob_reply::Body::Delete(OpaqueBlobDeleteReply {
                key: "grow".into(),
                removed
            }))
        );
    }
    assert!(s.phase1_blob(&b, &get).await.is_ok());
    assert!(s.phase1_blob(&c, &get).await.is_ok());
    cleanup(s, path).await;
}
