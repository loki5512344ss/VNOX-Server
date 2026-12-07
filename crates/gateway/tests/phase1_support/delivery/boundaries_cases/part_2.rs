#[tokio::test]
async fn parallel_writers_cannot_overfill() {
    let (s, path) = database().await;
    let b = actor(&account(), 1);
    register(&s, &b).await;
    fill(&s, std::slice::from_ref(&b), 255, 16384, 1000).await;
    let barrier = Arc::new(Barrier::new(4));
    let mut jobs = Vec::new();
    for n in 0..4 {
        let a = actor(&account(), 9000 + n);
        register(&s, &a).await;
        let b = b.clone();
        let db = Storage::connect_sqlite(&path).await.unwrap();
        let barrier = barrier.clone();
        jobs.push(tokio::spawn(async move {
            barrier.wait().await;
            let result = db.phase1_to_device(&a, &send(&b, 16384)).await;
            close(db).await;
            result
        }));
    }
    let mut ok = 0;
    for j in jobs {
        match j.await.unwrap() {
            Ok(_) => ok += 1,
            Err(e) => assert_eq!(e.code, 9),
        }
    }
    assert_eq!(ok, 1);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_to_device").await, 256);
    assert_eq!(
        scalar(&s, "SELECT SUM(length(ciphertext)) FROM lnex_to_device").await,
        4_194_304
    );
    cleanup(s, path).await;
}

#[tokio::test]
async fn pull_checks_full_encoded_response_budget() {
    let (s, path) = database().await;
    let b = actor(&account(), 1);
    let a = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    for _ in 0..16 {
        s.phase1_to_device(&a, &send(&b, 16384)).await.unwrap();
    }
    assert_eq!(pull(&s, &b).await.messages.len(), 16);
    // Only the incremental byte guard can reject an otherwise correct first row this large.
    sql(
        &s,
        "UPDATE lnex_to_device SET ciphertext=zeroblob(1048576) WHERE ordinal=1",
    )
    .await;
    let request = ToDeviceRequest {
        request_id: account(),
        body: Some(to_device_request::Body::Pull(ToDevicePull { limit: 16 })),
    };
    assert_eq!(s.phase1_to_device(&b, &request).await.unwrap_err().code, 11);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_to_device").await, 16);
    // An over-budget later row yields a fitting prefix, not an oversized result or silent loop.
    sql(
        &s,
        "UPDATE lnex_to_device SET ciphertext=zeroblob(16384) WHERE ordinal=1",
    )
    .await;
    sql(
        &s,
        "UPDATE lnex_to_device SET ciphertext=zeroblob(1048576) WHERE ordinal=2",
    )
    .await;
    let prefix = pull(&s, &b).await;
    assert_eq!(prefix.messages.len(), 1);
    assert!(prefix.has_more);
    ack(&s, &b, &prefix.messages[0].delivery_id).await;
    assert_eq!(s.phase1_to_device(&b, &request).await.unwrap_err().code, 11);
    cleanup(s, path).await;
}
