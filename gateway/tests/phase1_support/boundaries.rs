use super::*;

#[tokio::test]
async fn device_and_prekey_boundaries() {
    let (s, path) = database().await;
    let owner = account();
    let a = actor(&owner, 1);
    for n in 1..=16 {
        register(&s, &actor(&owner, n)).await;
    }
    let request = device(device_request::Body::Register(DeviceRegister {
        bundle: Some(DeviceBundle {
            identity_ed25519: vec![1; 32],
            identity_curve25519: vec![2; 32],
        }),
    }));
    assert_eq!(
        s.phase1_device(&actor(&owner, 17), &request)
            .await
            .unwrap_err()
            .code,
        9
    );
    publish(&s, &a, 1, 100).await;
    let make = |n: i64, key: Vec<u8>| {
        device(device_request::Body::PublishPrekeys(DevicePublishPrekeys {
            prekeys: vec![PublicPrekey {
                key_id: n.to_string(),
                key,
            }],
        }))
    };
    assert_eq!(
        s.phase1_device(&a, &make(101, vec![99; 32]))
            .await
            .unwrap_err()
            .code,
        9
    );
    assert_eq!(
        s.phase1_device(&a, &make(100, vec![99; 32]))
            .await
            .unwrap_err()
            .code,
        7
    );
    // Consume from separate initiating accounts to isolate pool behavior from the target budget.
    let c = actor(&account(), 200);
    register(&s, &c).await;
    s.phase1_device(&c, &claim(&a)).await.unwrap();
    let mut duplicate = vec![0; 32];
    duplicate[..8].copy_from_slice(&2i64.to_le_bytes());
    assert_eq!(
        s.phase1_device(&a, &make(101, duplicate))
            .await
            .unwrap_err()
            .code,
        7
    );
    publish(&s, &a, 101, 1).await;
    close(s).await;
    let s = Storage::connect_sqlite(&path).await.unwrap();
    assert_eq!(
        s.phase1_device(&a, &make(1, vec![99; 32]))
            .await
            .unwrap_err()
            .code,
        7
    );
    let overflow = device(device_request::Body::PublishPrekeys(DevicePublishPrekeys {
        prekeys: vec![PublicPrekey {
            key_id: "9223372036854775808".into(),
            key: vec![99; 32],
        }],
    }));
    assert_eq!(s.phase1_device(&a, &overflow).await.unwrap_err().code, 1);
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_prekeys").await, 100);
    cleanup(s, path).await;
}

#[tokio::test]
async fn blob_aggregate_count_and_bytes_are_independent() {
    for bytes in [false, true] {
        let (s, path) = database().await;
        let owner = account();
        let mut devices = Vec::new();
        for n in 1..=5 {
            let a = actor(&owner, n);
            register(&s, &a).await;
            devices.push(a);
        }
        let (count, size) = if bytes { (16, 65536) } else { (128, 1) };
        for a in devices.iter().take(4) {
            for n in 0..count {
                s.phase1_blob(a, &blob(&format!("k{n}"), size))
                    .await
                    .unwrap();
            }
        }
        assert_eq!(
            s.phase1_blob(&devices[0], &blob("overflow", 1))
                .await
                .unwrap_err()
                .code,
            9
        );
        assert_eq!(
            s.phase1_blob(&devices[4], &blob("overflow", 1))
                .await
                .unwrap_err()
                .code,
            9
        );
        // At capacity, an unchanged overwrite works; rejected growth retains previous value.
        s.phase1_blob(&devices[0], &blob("k0", size)).await.unwrap();
        if !bytes {
            assert_eq!(
                s.phase1_blob(&devices[0], &blob("k0", 65536))
                    .await
                    .unwrap()
                    .body
                    .unwrap(),
                opaque_blob_reply::Body::Put(OpaqueBlobPutReply { key: "k0".into() })
            );
        } else {
            s.phase1_blob(&devices[0], &blob("k0", 1)).await.unwrap();
            s.phase1_blob(&devices[0], &blob("k0", 65536))
                .await
                .unwrap();
            assert_eq!(
                s.phase1_blob(&devices[0], &blob("extra", 1))
                    .await
                    .unwrap_err()
                    .code,
                9
            );
            assert_eq!(
                scalar(&s, "SELECT SUM(length(ciphertext)) FROM lnex_blobs").await,
                4_194_304
            );
        }
        cleanup(s, path).await;
    }
}

async fn fill(
    s: &Storage,
    targets: &[vnox_gateway::domain::storage::phase1::Phase1Actor],
    per_device: usize,
    size: usize,
    start: u32,
) {
    // Every sender is registered and has <=16 pending per recipient, <=64 fresh sends.
    for sender in 0..per_device.div_ceil(16) {
        for (index, group) in targets.chunks(4).enumerate() {
            let a = actor(
                &account(),
                start + u32::try_from(sender * 100 + index).unwrap(),
            );
            register(s, &a).await;
            for target in group {
                for _ in 0..(per_device - sender * 16).min(16) {
                    s.phase1_to_device(&a, &send(target, size)).await.unwrap();
                }
            }
        }
    }
}

#[tokio::test]
async fn parallel_writers_share_one_last_account_byte() {
    let (s, path) = database().await;
    let owner = account();
    let mut targets = Vec::new();
    for n in 1..=5 {
        let a = actor(&owner, n);
        register(&s, &a).await;
        targets.push(a);
    }
    fill(&s, &targets[..3], 256, 16384, 1000).await;
    fill(&s, &targets[3..4], 255, 16384, 5000).await;
    let a = actor(&account(), 9000);
    register(&s, &a).await;
    s.phase1_to_device(&a, &send(&targets[3], 16383))
        .await
        .unwrap();
    assert_eq!(
        scalar(&s, "SELECT SUM(length(ciphertext)) FROM lnex_to_device").await,
        16_777_215
    );
    let barrier = Arc::new(Barrier::new(4));
    let mut jobs = Vec::new();
    for n in 0..4 {
        let a = actor(&account(), 10000 + n);
        register(&s, &a).await;
        let b = targets[4].clone();
        let db = Storage::connect_sqlite(&path).await.unwrap();
        let barrier = barrier.clone();
        jobs.push(tokio::spawn(async move {
            barrier.wait().await;
            let result = db.phase1_to_device(&a, &send(&b, 1)).await;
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
    assert_eq!(
        scalar(&s, "SELECT SUM(length(ciphertext)) FROM lnex_to_device").await,
        16_777_216
    );
    cleanup(s, path).await;
}

#[tokio::test]
async fn queue_and_blob_aggregate_quotas() {
    // Recipient-device count bound (bytes deliberately tiny).
    let (s, path) = database().await;
    let b = actor(&account(), 1);
    let a = actor(&account(), 2);
    register(&s, &b).await;
    register(&s, &a).await;
    fill(&s, std::slice::from_ref(&b), 256, 1, 1000).await;
    assert_eq!(
        s.phase1_to_device(&a, &send(&b, 1)).await.unwrap_err().code,
        9
    );
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_to_device").await, 256);
    cleanup(s, path).await;
    // Account count and account byte limits are reached independently with valid rows.
    for bytes in [false, true] {
        let (s, path) = database().await;
        let owner = account();
        let mut targets = Vec::new();
        for n in 1..=9 {
            let b = actor(&owner, n);
            register(&s, &b).await;
            targets.push(b);
        }
        let (devices, size) = if bytes { (4, 16384) } else { (8, 1) };
        fill(&s, &targets[..devices], 256, size, 1000).await;
        let a = actor(&account(), 9000);
        register(&s, &a).await;
        assert_eq!(
            s.phase1_to_device(&a, &send(&targets[8], 1))
                .await
                .unwrap_err()
                .code,
            9
        );
        assert_eq!(
            scalar(&s, "SELECT COUNT(*) FROM lnex_to_device").await,
            if bytes { 1024 } else { 2048 }
        );
        assert_eq!(
            scalar(&s, "SELECT SUM(length(ciphertext)) FROM lnex_to_device").await,
            if bytes { 16_777_216 } else { 2048 }
        );
        cleanup(s, path).await;
    }
}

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
