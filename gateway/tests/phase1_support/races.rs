use super::*;

async fn race_claims(
    s: &Storage,
    path: &str,
    a: &vnox_gateway::domain::storage::phase1::Phase1Actor,
    b: &vnox_gateway::domain::storage::phase1::Phase1Actor,
    expected_error: i32,
) {
    let barrier = Arc::new(Barrier::new(4));
    let mut jobs = Vec::new();
    for n in 0..4 {
        let db = Storage::connect_sqlite(path).await.unwrap();
        let barrier = barrier.clone();
        let a = actor(&a.account_id, 10 + n);
        register(s, &a).await;
        let r = claim(b);
        jobs.push(tokio::spawn(async move {
            barrier.wait().await;
            let r = db.phase1_device(&a, &r).await;
            close(db).await;
            r
        }));
    }
    let mut ok = 0;
    for job in jobs {
        match job.await.unwrap() {
            Ok(_) => ok += 1,
            Err(e) => assert_eq!(e.code, expected_error),
        }
    }
    assert_eq!(ok, 1);
}

#[tokio::test]
async fn parallel_accounts_share_one_last_claim_or_send_slot() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    publish(&s, &b, 1, 100).await;
    sql(&s,&format!("UPDATE lnex_accounts SET budget_clock_ms=2000000100000,mutation_window=3333333,claim_count=15,send_count=63 WHERE account_id='{}'",a.account_id)).await;
    race_claims(&s, &path, &a, &b, 10).await;
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_prekeys").await, 99);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_receipts").await, 1);
    let barrier = Arc::new(Barrier::new(4));
    let mut jobs = Vec::new();
    for n in 0..4 {
        let db = Storage::connect_sqlite(&path).await.unwrap();
        let barrier = barrier.clone();
        let a = actor(&a.account_id, 10 + n);
        let b = b.clone();
        jobs.push(tokio::spawn(async move {
            barrier.wait().await;
            let r = db.phase1_to_device(&a, &send(&b, 1)).await;
            close(db).await;
            r
        }));
    }
    let mut ok = 0;
    for j in jobs {
        match j.await.unwrap() {
            Ok(_) => ok += 1,
            Err(e) => assert_eq!(e.code, 10),
        }
    }
    assert_eq!(ok, 1);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_to_device").await, 1);
    assert_eq!(
        scalar(
            &s,
            &format!(
                "SELECT next_ordinal FROM lnex_devices WHERE device_id='{}'",
                b.device_id
            )
        )
        .await,
        2
    );
    close(s).await;
    let s = Storage::connect_sqlite(&path).await.unwrap();
    assert_eq!(
        s.phase1_to_device(&a, &send(&b, 1)).await.unwrap_err().code,
        10
    );
    assert_eq!(s.phase1_device(&a, &claim(&b)).await.unwrap_err().code, 10);
    cleanup(s, path).await;
}

#[tokio::test]
async fn parallel_target_claims_share_one_hour_slot() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    publish(&s, &b, 1, 100).await;
    sql(&s,&format!("UPDATE lnex_accounts SET budget_clock_ms=2000000100000,mutation_window=3333333 WHERE account_id='{}'",a.account_id)).await;
    s.phase1_device(&a, &claim(&b)).await.unwrap();
    race_claims(&s, &path, &a, &b, 10).await;
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_prekeys").await, 98);
    assert_eq!(
        scalar(&s, "SELECT SUM(claim_count) FROM lnex_accounts").await,
        2
    );
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_receipts").await, 2);
    cleanup(s, path).await;
}

#[tokio::test]
async fn ack_send_race_keeps_receipt_and_never_resurrects() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    let r = send(&b, 1);
    let original = s.phase1_to_device(&a, &r).await.unwrap();
    let id = pull(&s, &b).await.messages.remove(0).delivery_id;
    let db = Storage::connect_sqlite(&path).await.unwrap();
    let other = Storage::connect_sqlite(&path).await.unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let ba = barrier.clone();
    let bb = b.clone();
    let job = tokio::spawn(async move {
        ba.wait().await;
        let removed = ack(&db, &bb, &id).await;
        close(db).await;
        removed
    });
    barrier.wait().await;
    assert_eq!(other.phase1_to_device(&a, &r).await.unwrap(), original);
    assert_eq!(job.await.unwrap(), 1);
    close(other).await;
    assert!(pull(&s, &b).await.messages.is_empty());
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_receipts").await, 1);
    cleanup(s, path).await;
}

#[tokio::test]
async fn concurrent_claim_never_reuses_prekey() {
    let (s, path) = database().await;
    let b = actor(&account(), 1);
    register(&s, &b).await;
    publish(&s, &b, 1, 10).await;
    let barrier = Arc::new(Barrier::new(8));
    let mut jobs = Vec::new();
    for n in 0..8 {
        let a = actor(&account(), 10 + n);
        register(&s, &a).await;
        let db = Storage::connect_sqlite(&path).await.unwrap();
        let barrier = barrier.clone();
        let b = b.clone();
        jobs.push(tokio::spawn(async move {
            barrier.wait().await;
            let r = db.phase1_device(&a, &claim(&b)).await.unwrap();
            close(db).await;
            r
        }));
    }
    let mut ids = std::collections::HashSet::new();
    for j in jobs {
        if let Some(device_reply::Body::ClaimPrekey(v)) = j.await.unwrap().body {
            assert!(ids.insert(v.prekey.unwrap().key_id));
        } else {
            panic!();
        }
    }
    assert_eq!(ids.len(), 8);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_prekeys").await, 2);
    cleanup(s, path).await;
}

#[tokio::test]
async fn replay_and_fresh_claim_race_does_not_double_charge() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    let c = actor(&account(), 3);
    for actor in [&a, &b, &c] {
        register(&s, actor).await;
    }
    publish(&s, &b, 1, 10).await;
    publish(&s, &c, 1, 10).await;
    sql(&s,&format!("UPDATE lnex_accounts SET budget_clock_ms=2000000100000,mutation_window=3333333 WHERE account_id='{}'",a.account_id)).await;
    let r = claim(&b);
    let original = s.phase1_device(&a, &r).await.unwrap();
    sql(
        &s,
        &format!(
            "UPDATE lnex_accounts SET claim_count=15 WHERE account_id='{}'",
            a.account_id
        ),
    )
    .await;
    let db = Storage::connect_sqlite(&path).await.unwrap();
    let fresh = Storage::connect_sqlite(&path).await.unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let ba = barrier.clone();
    let aa = a.clone();
    let job = tokio::spawn(async move {
        ba.wait().await;
        let result = db.phase1_device(&aa, &r).await.unwrap();
        close(db).await;
        result
    });
    barrier.wait().await;
    fresh.phase1_device(&a, &claim(&c)).await.unwrap();
    assert_eq!(job.await.unwrap(), original);
    close(fresh).await;
    assert_eq!(
        scalar(
            &s,
            &format!(
                "SELECT claim_count FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        16
    );
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_receipts").await, 2);
    cleanup(s, path).await;
}
