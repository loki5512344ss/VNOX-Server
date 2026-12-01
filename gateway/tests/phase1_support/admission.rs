use super::*;

#[tokio::test]
async fn aligned_target_hour_refills_without_dropping_retained_evidence() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    publish(&s, &b, 1, 100).await;
    sql(&s,&format!("UPDATE lnex_accounts SET budget_clock_ms=2000001599999,mutation_window=3333335 WHERE account_id='{}'",a.account_id)).await;
    s.phase1_device(&a, &claim(&b)).await.unwrap();
    s.phase1_device(&a, &claim(&b)).await.unwrap();
    assert_eq!(s.phase1_device(&a, &claim(&b)).await.unwrap_err().code, 10);
    // Advance just one millisecond across both an aligned ten-minute and one-hour boundary.
    sql(&s,&format!("UPDATE lnex_accounts SET budget_clock_ms=2000001600000,send_count=64 WHERE account_id='{}'",a.account_id)).await;
    s.phase1_device(&a, &claim(&b)).await.unwrap();
    s.phase1_device(&a, &claim(&b)).await.unwrap();
    assert_eq!(s.phase1_device(&a, &claim(&b)).await.unwrap_err().code, 10);
    assert_eq!(
        scalar(
            &s,
            "SELECT COUNT(*) FROM lnex_receipts WHERE kind='claim_prekey'"
        )
        .await,
        4
    );
    assert_eq!(
        scalar(
            &s,
            &format!(
                "SELECT claim_count FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        2
    );
    assert_eq!(
        scalar(
            &s,
            &format!(
                "SELECT send_count FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        0
    );
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_prekeys").await, 96);
    cleanup(s, path).await;
}

#[tokio::test]
async fn account_claim_send_budgets_survive_devices_and_reopen() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let a2 = actor(&a.account_id, 2);
    register(&s, &a).await;
    register(&s, &a2).await;
    let owner = account();
    let mut targets = Vec::new();
    for n in 0..16 {
        let t = actor(&owner, 100 + n);
        register(&s, &t).await;
        publish(&s, &t, 1, 2).await;
        targets.push(t);
    }
    let extra = actor(&account(), 200);
    register(&s, &extra).await;
    publish(&s, &extra, 1, 1).await;
    // Freeze effective time well inside one future window so CI clock cannot cross a boundary.
    sql(&s,&format!("UPDATE lnex_accounts SET budget_clock_ms=2000000100000,mutation_window=3333333 WHERE account_id='{}'",a.account_id)).await;
    for (n, t) in targets.iter().enumerate() {
        s.phase1_device(if n % 2 == 0 { &a } else { &a2 }, &claim(t))
            .await
            .unwrap();
    }
    assert_eq!(
        s.phase1_device(&a, &claim(&extra)).await.unwrap_err().code,
        10
    );
    for n in 0..64 {
        s.phase1_to_device(
            if n % 2 == 0 { &a } else { &a2 },
            &send(&targets[n / 16], 1),
        )
        .await
        .unwrap();
    }
    assert_eq!(
        s.phase1_to_device(&a2, &send(&extra, 1))
            .await
            .unwrap_err()
            .code,
        10
    );
    close(s).await;
    let s = Storage::connect_sqlite(&path).await.unwrap();
    let a3 = actor(&a.account_id, 3);
    register(&s, &a3).await;
    assert_eq!(
        s.phase1_device(&a3, &claim(&extra)).await.unwrap_err().code,
        10
    );
    assert_eq!(
        s.phase1_to_device(&a3, &send(&extra, 1))
            .await
            .unwrap_err()
            .code,
        10
    );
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
    assert_eq!(
        scalar(
            &s,
            &format!(
                "SELECT send_count FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        64
    );
    s.migrate_phase1().await.unwrap();
    close(s).await;
    let s = Storage::connect_sqlite(&path).await.unwrap();
    assert_eq!(
        scalar(
            &s,
            "SELECT COUNT(*) FROM lnex_receipts WHERE kind='claim_prekey'"
        )
        .await,
        16
    );
    cleanup(s, path).await;
}

#[tokio::test]
async fn durable_failure_and_replay_charge_rules() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    publish(&s, &b, 1, 3).await;
    let c = claim(&b);
    let original = s.phase1_device(&a, &c).await.unwrap();
    let send_request = send(&b, 1);
    let sent = s.phase1_to_device(&a, &send_request).await.unwrap();
    sql(&s,&format!("UPDATE lnex_accounts SET budget_clock_ms=2000000100000,mutation_window=3333333,claim_count=16,send_count=64 WHERE account_id='{}'",a.account_id)).await;
    // Move retained receipts to the same effective instant for replay at exhausted budgets.
    sql(
        &s,
        "UPDATE lnex_receipts SET created_at=2000000100000,charged_hour=555555",
    )
    .await;
    assert_eq!(s.phase1_device(&a, &c).await.unwrap(), original);
    assert_eq!(s.phase1_to_device(&a, &send_request).await.unwrap(), sent);
    let mut changed = send_request.clone();
    if let Some(to_device_request::Body::Send(v)) = &mut changed.body {
        v.ciphertext[0] ^= 1;
    }
    assert_eq!(s.phase1_to_device(&a, &changed).await.unwrap_err().code, 7);
    assert_eq!(s.phase1_device(&a, &claim(&b)).await.unwrap_err().code, 10);
    assert_eq!(
        s.phase1_to_device(&a, &send(&b, 1)).await.unwrap_err().code,
        10
    );
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_receipts").await, 2);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_prekeys").await, 2);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_to_device").await, 1);
    assert_eq!(
        scalar(
            &s,
            &format!(
                "SELECT budget_clock_ms FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        2_000_000_100_000
    );
    // A database abort rolls back the already queued budget/ordinal updates.
    sql(
        &s,
        &format!(
            "UPDATE lnex_accounts SET send_count=0 WHERE account_id='{}'",
            a.account_id
        ),
    )
    .await;
    sql(&s,"CREATE TRIGGER phase1_abort BEFORE INSERT ON lnex_receipts BEGIN SELECT RAISE(ABORT,'test abort'); END").await;
    assert_eq!(
        s.phase1_to_device(&a, &send(&b, 1)).await.unwrap_err().code,
        11
    );
    assert_eq!(
        scalar(
            &s,
            &format!(
                "SELECT send_count FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        0
    );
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
    sql(
        &s,
        &format!(
            "UPDATE lnex_accounts SET claim_count=0 WHERE account_id='{}'",
            a.account_id
        ),
    )
    .await;
    assert_eq!(s.phase1_device(&a, &claim(&b)).await.unwrap_err().code, 11);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_prekeys").await, 2);
    assert_eq!(
        scalar(
            &s,
            &format!(
                "SELECT claim_count FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        0
    );
    sql(&s, "DROP TRIGGER phase1_abort").await;
    cleanup(s, path).await;
}

#[tokio::test]
async fn receipt_limit_replay_and_expiry() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    publish(&s, &b, 1, 3).await;
    let c = claim(&b);
    let claimed = s.phase1_device(&a, &c).await.unwrap();
    let r = send(&b, 1);
    let original = s.phase1_to_device(&a, &r).await.unwrap();
    // Clone valid send receipts with independent canonical request UUIDs, no queue dependency.
    sql(&s,&format!("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<4094) INSERT INTO lnex_receipts SELECT actor_account_id,actor_device_id,kind,printf('00000000-0000-4000-8000-%012x',x),body_hash,result,created_at,target_device_id,charged_hour FROM lnex_receipts,n WHERE kind='send' AND request_id='{}'",r.request_id)).await;
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_receipts").await, 4096);
    assert_eq!(
        s.phase1_to_device(&a, &send(&b, 1)).await.unwrap_err().code,
        9
    );
    assert_eq!(s.phase1_device(&a, &claim(&b)).await.unwrap_err().code, 9);
    assert_eq!(s.phase1_to_device(&a, &r).await.unwrap(), original);
    assert_eq!(s.phase1_device(&a, &c).await.unwrap(), claimed);
    // Advance effective account clock by exactly eight days, making claims/acked sends eligible.
    sql(&s,"UPDATE lnex_accounts SET budget_clock_ms=2000000100000,mutation_window=3333333,claim_count=0,send_count=0").await;
    sql(
        &s,
        "UPDATE lnex_receipts SET created_at=1999308900000,charged_hour=555363",
    )
    .await;
    assert_eq!(s.phase1_to_device(&a, &r).await.unwrap(), original); // pending send never expires
    let message = pull(&s, &b).await.messages.remove(0);
    ack(&s, &b, &message.delivery_id).await;
    let fresh = s.phase1_to_device(&a, &r).await.unwrap();
    assert_ne!(fresh, original);
    assert_ne!(s.phase1_device(&a, &c).await.unwrap(), claimed);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_receipts").await, 2);
    assert_eq!(
        scalar(
            &s,
            &format!(
                "SELECT claim_count FROM lnex_accounts WHERE account_id='{}'",
                a.account_id
            )
        )
        .await,
        1
    );
    cleanup(s, path).await;
}

#[tokio::test]
async fn self_target_claims_have_no_budget_exemption() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&a.account_id, 2);
    register(&s, &a).await;
    register(&s, &b).await;
    publish(&s, &b, 1, 100).await;
    s.phase1_device(&a, &claim(&b)).await.unwrap();
    s.phase1_device(&b, &claim(&b)).await.unwrap();
    assert_eq!(s.phase1_device(&a, &claim(&b)).await.unwrap_err().code, 10);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_prekeys").await, 98);
    cleanup(s, path).await;
}
