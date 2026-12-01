use super::*;

#[tokio::test]
async fn semantic_key_identifier_bundle_and_batch_bounds() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    register(&s, &a).await;
    for length in [0, 31, 33, 257] {
        let request = device(device_request::Body::Register(DeviceRegister {
            bundle: Some(DeviceBundle {
                identity_ed25519: vec![1; length],
                identity_curve25519: vec![2; 32],
            }),
        }));
        assert_eq!(s.phase1_device(&a, &request).await.unwrap_err().code, 1);
    }
    let publish_request = |prekeys: Vec<PublicPrekey>| {
        device(device_request::Body::PublishPrekeys(DevicePublishPrekeys {
            prekeys,
        }))
    };
    for id in ["0", "-1", "01", "9223372036854775808", ""] {
        assert_eq!(
            s.phase1_device(
                &a,
                &publish_request(vec![PublicPrekey {
                    key_id: id.into(),
                    key: vec![3; 32]
                }])
            )
            .await
            .unwrap_err()
            .code,
            1
        );
    }
    for size in [0, 31, 33] {
        assert_eq!(
            s.phase1_device(
                &a,
                &publish_request(vec![PublicPrekey {
                    key_id: "1".into(),
                    key: vec![3; size]
                }])
            )
            .await
            .unwrap_err()
            .code,
            1
        );
    }
    for count in [0, 101] {
        assert_eq!(
            s.phase1_device(
                &a,
                &publish_request(
                    (0..count)
                        .map(|n| PublicPrekey {
                            key_id: (n + 1).to_string(),
                            key: vec![3; 32]
                        })
                        .collect()
                )
            )
            .await
            .unwrap_err()
            .code,
            1
        );
    }
    let ack_request = |ids: Vec<String>| ToDeviceRequest {
        request_id: account(),
        body: Some(to_device_request::Body::Ack(ToDeviceAck {
            delivery_ids: ids,
        })),
    };
    assert_eq!(
        s.phase1_to_device(&a, &ack_request((0..64).map(|_| account()).collect()))
            .await
            .unwrap()
            .body,
        Some(to_device_reply::Body::Ack(ToDeviceAckReply { removed: 0 }))
    );
    let id = account();
    assert_eq!(
        s.phase1_to_device(&a, &ack_request(vec![id.clone(), id]))
            .await
            .unwrap_err()
            .code,
        1
    );
    for limit in [1, 16] {
        s.phase1_to_device(
            &a,
            &ToDeviceRequest {
                request_id: account(),
                body: Some(to_device_request::Body::Pull(ToDevicePull { limit })),
            },
        )
        .await
        .unwrap();
    }
    s.phase1_blob(&a, &blob(&"a".repeat(64), 1)).await.unwrap();
    assert_eq!(
        s.phase1_blob(&a, &blob(&"a".repeat(65), 1))
            .await
            .unwrap_err()
            .code,
        1
    );
    let mut malformed = a.clone();
    malformed.account_id.clear();
    assert_eq!(
        s.phase1_blob(&malformed, &blob("x", 1))
            .await
            .unwrap_err()
            .code,
        3
    );
    malformed = a.clone();
    malformed.device_id = "G".repeat(64);
    assert_eq!(
        s.phase1_blob(&malformed, &blob("x", 1))
            .await
            .unwrap_err()
            .code,
        3
    );
    assert_eq!(scalar(&s, "SELECT COUNT(*) FROM lnex_receipts").await, 0);
    cleanup(s, path).await;
}
