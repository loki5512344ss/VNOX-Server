#[tokio::test]
async fn missing_body_and_invalid_semantic_values_are_rejected() {
    use phase1_support::*;
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    register(&s, &a).await;
    for request in [
        DeviceRequest {
            request_id: account(),
            body: None,
        },
        device(device_request::Body::Register(DeviceRegister {
            bundle: None,
        })),
        device(device_request::Body::Register(DeviceRegister {
            bundle: Some(DeviceBundle {
                identity_ed25519: vec![1; 31],
                identity_curve25519: vec![2; 32],
            }),
        })),
        DeviceRequest {
            request_id: "INVALID".into(),
            body: Some(device_request::Body::PrekeyCount(DevicePrekeyCount {})),
        },
    ] {
        assert_eq!(s.phase1_device(&a, &request).await.unwrap_err().code, 1);
    }
    for (algorithm, message_type) in [("unknown", 0), ("ln.encryption.olm.v1", 2)] {
        let mut r = send(&a, 1);
        if let Some(to_device_request::Body::Send(v)) = &mut r.body {
            v.algorithm = algorithm.into();
            v.message_type = message_type;
        }
        assert_eq!(s.phase1_to_device(&a, &r).await.unwrap_err().code, 1);
    }
    for key in ["", "../x", "A", "-x", "a/b"] {
        assert_eq!(s.phase1_blob(&a, &blob(key, 1)).await.unwrap_err().code, 1);
    }
    cleanup(s, path).await;
}

#[tokio::test]
async fn protobuf_unknown_sender_fields_never_supply_authority() {
    use phase1_support::*;
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    let request = send(&b, 1);
    let mut bytes = request.encode_to_vec();
    // Unallocated tag 15, length-delimited purported sender identity, ignored by prost.
    bytes.extend_from_slice(&[122, 6]);
    bytes.extend_from_slice(b"forged");
    let decoded = ToDeviceRequest::decode(bytes.as_slice()).unwrap();
    assert_eq!(decoded, request);
    s.phase1_to_device(&a, &decoded).await.unwrap();
    let envelope = pull(&s, &b).await.messages.remove(0);
    assert_eq!(envelope.sender_account_id, a.account_id);
    assert_eq!(envelope.sender_device_id, a.device_id);
    assert_eq!(envelope.sender_key, vec![2; 32]);
    cleanup(s, path).await;
}
