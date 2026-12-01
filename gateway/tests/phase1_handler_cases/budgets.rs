use super::*;
use vnox_gateway::domain::storage::Storage;

#[tokio::test]
async fn same_account_parallel_sessions_share_durable_last_slot() {
    let (storage, path) = db::database().await;
    let s1 = state(storage).await;
    let s2 = state(Storage::connect_sqlite(&path).await.unwrap()).await;
    let a = db::actor(&db::account(), 40);
    let a2 = db::actor(&a.account_id, 41);
    db::register(&s1.storage, &a).await;
    db::register(&s1.storage, &a2).await;
    let mut targets = Vec::new();
    let owner = db::account();
    for n in 0..9 {
        let t = db::actor(&owner, 1000 + n);
        db::register(&s1.storage, &t).await;
        db::publish(&s1.storage, &t, 1, 4).await;
        targets.push(t);
    }
    db::sql(&s1.storage, &format!("UPDATE lnex_accounts SET budget_clock_ms=2000000100000,mutation_window=3333333 WHERE account_id='{}'", a.account_id)).await;
    let sid1 = admit(&s1, &a).await;
    let sid2 = admit(&s2, &a2).await;
    assert_ne!(sid1, sid2);
    let mut w1 = Wire::new();
    let mut w2 = Wire::new();
    w1.features(&s1, &sid1, true).await;
    w2.features(&s2, &sid2, true).await;
    for n in 0..15 {
        d_ok(
            w1.device(&s1, &sid1, &db::claim(&targets[n / 2]), false)
                .await,
        );
    }
    for n in 0..63 {
        q_ok(
            w1.queue(&s1, &sid1, &db::send(&targets[n / 16], 1), false)
                .await,
        );
    }
    let c1 = db::claim(&targets[8]);
    let c2 = db::claim(&targets[8]);
    let (r1, r2) = tokio::join!(
        w1.device(&s1, &sid1, &c1, false),
        w2.device(&s2, &sid2, &c2, false)
    );
    let mut successes = 0;
    for r in [r1, r2] {
        match r.outcome.as_ref().unwrap() {
            device_result::Outcome::Result(_) => {
                d_ok(r);
                successes += 1;
            }
            _ => d_err(r, 10),
        }
    }
    assert_eq!(successes, 1);
    let q1 = db::send(&targets[4], 1);
    let q2 = db::send(&targets[4], 1);
    let (r1, r2) = tokio::join!(
        w1.queue(&s1, &sid1, &q1, false),
        w2.queue(&s2, &sid2, &q2, false)
    );
    let mut successes = 0;
    for r in [r1, r2] {
        match r.outcome.as_ref().unwrap() {
            to_device_result::Outcome::Result(_) => {
                q_ok(r);
                successes += 1;
            }
            _ => q_err(r, 10),
        }
    }
    assert_eq!(successes, 1);
    for (column, expected) in [("claim_count", 16), ("send_count", 64)] {
        assert_eq!(
            db::scalar(
                &s1.storage,
                &format!(
                    "SELECT {column} FROM lnex_accounts WHERE account_id='{}'",
                    a.account_id
                )
            )
            .await,
            expected
        );
    }
    assert_eq!(
        db::scalar(&s1.storage, "SELECT COUNT(*) FROM lnex_prekeys").await,
        36 - 16
    );
    assert_eq!(
        db::scalar(&s1.storage, "SELECT COUNT(*) FROM lnex_to_device").await,
        64
    );
    assert_eq!(
        db::scalar(&s1.storage, "SELECT COUNT(*) FROM lnex_receipts").await,
        80
    );
    assert!(s1.rate_limiter.try_consume(&sid1) && s2.rate_limiter.try_consume(&sid2));
    w1.ping(&s1, &sid1).await;
    w2.ping(&s2, &sid2).await;
    close_state(s1).await;
    close_state(s2).await;
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn parallel_sessions_share_target_hour_and_pending_sender_share() {
    let (storage, path) = db::database().await;
    let s1 = state(storage).await;
    let s2 = state(Storage::connect_sqlite(&path).await.unwrap()).await;
    let a = db::actor(&db::account(), 50);
    let a2 = db::actor(&a.account_id, 51);
    let target = db::actor(&db::account(), 52);
    for a in [&a, &a2, &target] {
        db::register(&s1.storage, a).await;
    }
    db::publish(&s1.storage, &target, 1, 10).await;
    db::sql(&s1.storage, &format!("UPDATE lnex_accounts SET budget_clock_ms=2000000100000,mutation_window=3333333 WHERE account_id='{}'", a.account_id)).await;
    let sid1 = admit(&s1, &a).await;
    let sid2 = admit(&s2, &a2).await;
    let mut w1 = Wire::new();
    let mut w2 = Wire::new();
    w1.features(&s1, &sid1, true).await;
    w2.features(&s2, &sid2, true).await;
    let c1 = db::claim(&target);
    let c2 = db::claim(&target);
    let (r1, r2) = tokio::join!(
        w1.device(&s1, &sid1, &c1, false),
        w2.device(&s2, &sid2, &c2, false)
    );
    d_ok(r1);
    d_ok(r2);
    d_err(w2.device(&s2, &sid2, &db::claim(&target), false).await, 10);
    assert_eq!(
        db::scalar(&s1.storage, "SELECT COUNT(*) FROM lnex_prekeys").await,
        8
    );
    for _ in 0..8 {
        let q1 = db::send(&target, 16384);
        let q2 = db::send(&target, 16384);
        let (r1, r2) = tokio::join!(
            w1.queue(&s1, &sid1, &q1, false),
            w2.queue(&s2, &sid2, &q2, false)
        );
        q_ok(r1);
        q_ok(r2);
    }
    q_err(w1.queue(&s1, &sid1, &db::send(&target, 1), false).await, 9);
    assert_eq!(
        db::scalar(&s1.storage, "SELECT COUNT(*) FROM lnex_to_device").await,
        16
    );
    assert_eq!(
        db::scalar(
            &s1.storage,
            "SELECT SUM(length(ciphertext)) FROM lnex_to_device"
        )
        .await,
        262144
    );
    assert_eq!(
        db::scalar(
            &s1.storage,
            &format!(
                "SELECT send_count FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        16
    );
    assert!(s1.rate_limiter.try_consume(&sid1) && s2.rate_limiter.try_consume(&sid2));
    w1.ping(&s1, &sid1).await;
    w2.ping(&s2, &sid2).await;
    close_state(s1).await;
    close_state(s2).await;
    tokio::fs::remove_file(path).await.unwrap();
}
