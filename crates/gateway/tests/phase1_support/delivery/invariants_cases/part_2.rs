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
