use super::*;

/// Opt-in only: the caller must supply a disposable PostgreSQL test database.
#[tokio::test]
#[ignore = "requires VNOX_PHASE1_TEST_POSTGRES_URL for an explicitly supplied test database"]
async fn isolated_postgres_storage_and_connection_race() {
    let raw = std::env::var("VNOX_PHASE1_TEST_POSTGRES_URL").expect("explicit test URL required");
    let admin = sqlx::PgPool::connect(&raw)
        .await
        .expect("test database connection failed");
    let schema = format!("phase1_{}", uuid::Uuid::new_v4().simple());
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&admin)
        .await
        .unwrap();
    let mut scoped = url::Url::parse(&raw).unwrap();
    scoped
        .query_pairs_mut()
        .append_pair("options", &format!("-csearch_path={schema}"));
    let s = Storage::connect_postgres(scoped.as_str())
        .await
        .expect("isolated test migration failed");
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    publish(&s, &b, 1, 100).await;
    let c = claim(&b);
    let claimed = s.phase1_device(&a, &c).await.unwrap();
    assert_eq!(s.phase1_device(&a, &c).await.unwrap(), claimed);
    s.phase1_device(&a, &claim(&b)).await.unwrap();
    assert_eq!(s.phase1_device(&a, &claim(&b)).await.unwrap_err().code, 10);
    s.phase1_blob(&a, &blob("x", 65536)).await.unwrap();
    s.phase1_blob(&a, &blob("x", 1)).await.unwrap();
    for _ in 0..15 {
        s.phase1_to_device(&a, &send(&b, 1)).await.unwrap();
    }
    let barrier = Arc::new(Barrier::new(4));
    let mut jobs = Vec::new();
    for _ in 0..4 {
        let db = Storage::connect_postgres(scoped.as_str()).await.unwrap();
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
    for j in jobs {
        match j.await.unwrap() {
            Ok(_) => ok += 1,
            Err(e) => assert_eq!(e.code, 9),
        }
    }
    assert_eq!(ok, 1);
    let items = pull(&s, &b).await;
    assert_eq!(items.messages.len(), 16);
    let id = &items.messages[0].delivery_id;
    assert_eq!(ack(&s, &a, id).await, 0);
    assert_eq!(ack(&s, &b, id).await, 1);
    close(s).await;
    let s = Storage::connect_postgres(scoped.as_str()).await.unwrap();
    s.migrate_phase1().await.unwrap();
    assert_eq!(pull(&s, &b).await.messages.len(), 15);
    close(s).await;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
}
