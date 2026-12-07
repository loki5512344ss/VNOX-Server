use super::*;
use std::sync::Arc;
use vnox_gateway::domain::{rate_limit::RateLimiter, session, storage::Storage};

#[tokio::test]
async fn reconnect_and_reopen_cannot_refill_account_budget() {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let a = db::actor(&db::account(), 140);
    let a2 = db::actor(&a.account_id, 141);
    let sid = admit(&s, &a).await;
    let mut w = Wire::new();
    w.features(&s, &sid, true).await;
    d_ok(w.device(&s, &sid, &registration(), true).await);
    db::sql(&s.storage,&format!("UPDATE lnex_accounts SET budget_clock_ms=2000000100000,mutation_window=3333333 WHERE account_id='{}'",a.account_id)).await;
    let owner = db::account();
    let mut targets = Vec::new();
    for n in 0..9 {
        let target = db::actor(&owner, 2000 + n);
        db::register(&s.storage, &target).await;
        db::publish(&s.storage, &target, 1, 4).await;
        targets.push(target);
    }
    let claim = db::claim(&targets[0]);
    let claimed = w.device(&s, &sid, &claim, true).await;
    d_ok(claimed.clone());
    for n in 1..16 {
        d_ok(w.device(&s, &sid, &db::claim(&targets[n / 2]), true).await);
    }
    let send = db::send(&targets[0], 1);
    let sent = w.queue(&s, &sid, &send, true).await;
    q_ok(sent.clone());
    for n in 1..64 {
        q_ok(
            w.queue(&s, &sid, &db::send(&targets[n / 16], 1), true)
                .await,
        );
    }
    let c = db::claim(&targets[8]);
    let q = db::send(&targets[8], 1);
    // A new UUID/session and a feature re-report do not reset durable budgets.
    session::remove(&s.sessions, &sid).await;
    s.rate_limiter.remove(&sid);
    let sid = admit(&s, &a).await;
    let mut w = Wire::new();
    w.features(&s, &sid, true).await;
    w.features(&s, &sid, true).await;
    d_err(w.device(&s, &sid, &c, true).await, 10);
    q_err(w.queue(&s, &sid, &q, true).await, 10);
    w.ping(&s, &sid).await;
    let independent = state(Storage::connect_sqlite(&path).await.unwrap()).await;
    // Explicitly close every Storage pool before opening a fresh process-equivalent state.
    close_state(s).await;
    close_state(independent).await;
    let mut s = state(Storage::connect_sqlite(&path).await.unwrap()).await;
    let sid = admit(&s, &a).await;
    let mut w = Wire::new();
    w.features(&s, &sid, true).await;
    let sid2 = admit(&s, &a2).await;
    let mut w2 = Wire::new();
    w2.features(&s, &sid2, true).await;
    d_ok(w2.device(&s, &sid2, &registration(), true).await);
    for (wire, sid) in [(&mut w, &sid), (&mut w2, &sid2)] {
        d_err(wire.device(&s, sid, &c, true).await, 10);
        q_err(wire.queue(&s, sid, &q, true).await, 10);
        wire.ping(&s, sid).await;
    }
    assert_eq!(w.device(&s, &sid, &claim, true).await, claimed);
    assert_eq!(w.queue(&s, &sid, &send, true).await, sent);
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_prekeys").await,
        36 - 16
    );
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_to_device").await,
        64
    );
    assert_eq!(
        db::scalar(
            &s.storage,
            &format!(
                "SELECT claim_count FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        16
    );
    assert_eq!(
        db::scalar(
            &s.storage,
            &format!(
                "SELECT send_count FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        64
    );
    // Receipt replay is still subject to the separate session throttle.
    s.rate_limiter = Arc::new(RateLimiter::new(f32::MIN_POSITIVE, 1));
    assert_eq!(w.device(&s, &sid, &claim, true).await, claimed);
    d_err(w.device(&s, &sid, &claim, true).await, 10);
    q_err(w.queue(&s, &sid, &send, true).await, 10);
    w.ping(&s, &sid).await;
    // Separate verified accounts have their own allowance: NOT a Sybil-resistance claim.
    let outsider = db::actor(&db::account(), 142);
    db::register(&s.storage, &outsider).await;
    let other_sid = admit(&s, &outsider).await;
    let mut other = Wire::new();
    other.features(&s, &other_sid, true).await;
    d_ok(
        other
            .device(&s, &other_sid, &db::claim(&targets[8]), true)
            .await,
    );
    let other_sid = admit(&s, &outsider).await;
    other.features(&s, &other_sid, true).await;
    q_ok(
        other
            .queue(&s, &other_sid, &db::send(&targets[8], 1), true)
            .await,
    );
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_prekeys").await,
        19
    );
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_to_device").await,
        65
    );
    assert_eq!(
        db::scalar(
            &s.storage,
            &format!(
                "SELECT claim_count+send_count FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        80
    );
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_receipts").await,
        82
    );
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}
