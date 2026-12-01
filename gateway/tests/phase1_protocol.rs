#![allow(clippy::unwrap_used, clippy::panic)]
use prost::Message;
use vnox_gateway::proto::*;
#[path = "unit/phase1_error_codes.rs"]
mod error_codes;
mod phase1_support;

#[test]
fn new_ids_round_trip_without_legacy_collision() {
    for (raw, id) in [
        (0x250, PacketId::DeviceRequest),
        (0x251, PacketId::DeviceResult),
        (0x252, PacketId::ToDeviceRequest),
        (0x253, PacketId::ToDeviceResult),
        (0x254, PacketId::OpaqueBlobRequest),
        (0x255, PacketId::OpaqueBlobResult),
    ] {
        assert_eq!(PacketId::from_u16(raw), Some(id));
        assert_eq!(id as u16, raw);
    }
    assert_eq!(PacketId::from_u16(3), Some(PacketId::Session));
    assert_eq!(PacketId::from_u16(0x232), Some(PacketId::ClientFeatures));
    for raw in 0..=u16::MAX {
        if let Some(id) = PacketId::from_u16(raw) {
            assert_eq!(id as u16, raw);
        }
    }
}

#[test]
fn capability_fields_are_additive() {
    assert!(!Session::decode(&[][..]).unwrap().lnex_phase1);
    assert!(!ClientFeatures::decode(&[][..]).unwrap().lnex_phase1);
    assert_eq!(
        Session {
            lnex_phase1: true,
            ..Default::default()
        }
        .encode_to_vec(),
        vec![72, 1]
    );
    assert_eq!(
        ClientFeatures {
            lnex_phase1: true,
            ..Default::default()
        }
        .encode_to_vec(),
        vec![32, 1]
    );
}

#[test]
fn serialized_max_pull_is_below_one_mib() {
    let message = ToDeviceEnvelope {
        delivery_id: uuid::Uuid::new_v4().to_string(),
        ordinal: i64::MAX.to_string(),
        sender_account_id: uuid::Uuid::new_v4().to_string(),
        sender_device_id: "a".repeat(64),
        sender_key: vec![1; 32],
        algorithm: "ln.encryption.olm.v1".into(),
        message_type: 1,
        ciphertext: vec![1; 16384],
    };
    let result = ToDeviceResult {
        request_id: uuid::Uuid::new_v4().to_string(),
        outcome: Some(to_device_result::Outcome::Result(ToDeviceReply {
            body: Some(to_device_reply::Body::Pull(ToDevicePullReply {
                messages: vec![message; 16],
                has_more: true,
            })),
        })),
    };
    assert_eq!(result.encoded_len(), result.encode_to_vec().len());
    assert!(result.encoded_len() <= 1_048_576);
}

fn round_trip<T: Message + Default + PartialEq + std::fmt::Debug>(message: T) {
    assert_eq!(
        T::decode(message.encode_to_vec().as_slice()).unwrap(),
        message
    );
}

#[test]
fn protobuf_operations_and_errors_round_trip() {
    let bundle = DeviceBundle {
        identity_ed25519: vec![1; 32],
        identity_curve25519: vec![2; 32],
    };
    let device = PublicDevice {
        account_id: uuid::Uuid::new_v4().to_string(),
        device_id: "a".repeat(64),
        bundle: Some(bundle.clone()),
    };
    let prekey = PublicPrekey {
        key_id: "1".into(),
        key: vec![3; 32],
    };
    for (tag, body) in [
        (
            2,
            device_request::Body::Register(DeviceRegister {
                bundle: Some(bundle),
            }),
        ),
        (
            3,
            device_request::Body::List(DeviceList {
                account_id: device.account_id.clone(),
            }),
        ),
        (
            4,
            device_request::Body::PublishPrekeys(DevicePublishPrekeys {
                prekeys: vec![prekey.clone()],
            }),
        ),
        (
            5,
            device_request::Body::ClaimPrekey(DeviceClaimPrekey {
                account_id: device.account_id.clone(),
                device_id: device.device_id.clone(),
            }),
        ),
        (6, device_request::Body::PrekeyCount(DevicePrekeyCount {})),
    ] {
        let r = DeviceRequest {
            request_id: String::new(),
            body: Some(body),
        };
        assert_eq!(r.encode_to_vec()[0], tag * 8 + 2);
        round_trip(r);
    }
    for body in [
        device_reply::Body::Register(DeviceRegisterReply {
            device: Some(device.clone()),
        }),
        device_reply::Body::List(DeviceListReply {
            devices: vec![device.clone()],
        }),
        device_reply::Body::PublishPrekeys(DevicePublishPrekeysReply { available: 100 }),
        device_reply::Body::ClaimPrekey(DeviceClaimPrekeyReply {
            device: Some(device),
            prekey: Some(prekey),
        }),
        device_reply::Body::PrekeyCount(DevicePrekeyCountReply { available: 100 }),
    ] {
        round_trip(DeviceResult {
            request_id: uuid::Uuid::new_v4().to_string(),
            outcome: Some(device_result::Outcome::Result(DeviceReply {
                body: Some(body),
            })),
        });
    }
    for body in [
        to_device_request::Body::Send(ToDeviceSend {
            recipient_account_id: uuid::Uuid::new_v4().to_string(),
            recipient_device_id: "b".repeat(64),
            algorithm: "ln.encryption.olm.v1".into(),
            message_type: 0,
            ciphertext: vec![1],
        }),
        to_device_request::Body::Pull(ToDevicePull { limit: 16 }),
        to_device_request::Body::Ack(ToDeviceAck {
            delivery_ids: vec![uuid::Uuid::new_v4().to_string()],
        }),
    ] {
        round_trip(ToDeviceRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            body: Some(body),
        });
    }
    for body in [
        to_device_reply::Body::Send(ToDeviceSendReply {
            delivery_id: uuid::Uuid::new_v4().to_string(),
            ordinal: "1".into(),
        }),
        to_device_reply::Body::Pull(ToDevicePullReply {
            messages: vec![],
            has_more: false,
        }),
        to_device_reply::Body::Ack(ToDeviceAckReply { removed: 64 }),
    ] {
        round_trip(ToDeviceResult {
            request_id: uuid::Uuid::new_v4().to_string(),
            outcome: Some(to_device_result::Outcome::Result(ToDeviceReply {
                body: Some(body),
            })),
        });
    }
    for body in [
        opaque_blob_request::Body::Put(OpaqueBlobPut {
            key: "x".into(),
            ciphertext: vec![1],
        }),
        opaque_blob_request::Body::Get(OpaqueBlobGet { key: "x".into() }),
        opaque_blob_request::Body::Delete(OpaqueBlobDelete { key: "x".into() }),
    ] {
        round_trip(OpaqueBlobRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            body: Some(body),
        });
    }
    for body in [
        opaque_blob_reply::Body::Put(OpaqueBlobPutReply { key: "x".into() }),
        opaque_blob_reply::Body::Get(OpaqueBlobGetReply {
            key: "x".into(),
            ciphertext: vec![1],
        }),
        opaque_blob_reply::Body::Delete(OpaqueBlobDeleteReply {
            key: "x".into(),
            removed: false,
        }),
    ] {
        round_trip(OpaqueBlobResult {
            request_id: uuid::Uuid::new_v4().to_string(),
            outcome: Some(opaque_blob_result::Outcome::Result(OpaqueBlobReply {
                body: Some(body),
            })),
        });
    }
    for code in 1..=11 {
        let e = Phase1Error {
            code,
            message: "safe error".into(),
        };
        round_trip(DeviceResult {
            request_id: String::new(),
            outcome: Some(device_result::Outcome::Error(e.clone())),
        });
        round_trip(ToDeviceResult {
            request_id: String::new(),
            outcome: Some(to_device_result::Outcome::Error(e.clone())),
        });
        round_trip(OpaqueBlobResult {
            request_id: String::new(),
            outcome: Some(opaque_blob_result::Outcome::Error(e)),
        });
    }
}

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
