use vnox_gateway::{
    domain::storage::phase1::*,
    proto::v5::{self, ClientFrame, ServerFrame, client_frame::Body, server_frame::Body as Out},
};

pub fn frame_request_id(id: &str) -> u64 {
    let parsed = uuid::Uuid::parse_str(id).expect("test request id must be a UUID");
    let id = parsed.as_u128() as u64;
    assert_ne!(id, 0, "frame request_id must be nonzero");
    id
}

fn v5_device_body(r: &DeviceRequest) -> Body {
    use device_request::Body as In;
    match r.body.as_ref().expect("test request body") {
        In::Register(v) => Body::RegisterDevice(v5::RegisterDevice {
            bundle: v
                .bundle
                .as_ref()
                .map(|b| v5::DeviceBundle {
                    identity_ed25519: b.identity_ed25519.clone(),
                    identity_curve25519: b.identity_curve25519.clone(),
                }),
        }),
        In::List(v) => Body::ListDevices(v5::ListDevices {
            account_id: v.account_id.clone(),
        }),
        In::PublishPrekeys(v) => Body::PublishPrekeys(v5::PublishPrekeys {
            prekeys: v
                .prekeys
                .iter()
                .map(|k| v5::PublicPrekey {
                    key_id: k.key_id.clone(),
                    key: k.key.clone(),
                })
                .collect(),
        }),
        In::ClaimPrekey(v) => Body::ClaimPrekey(v5::ClaimPrekey {
            account_id: v.account_id.clone(),
            device_id: v.device_id.clone(),
        }),
        In::PrekeyCount(_) => Body::CountPrekeys(v5::CountPrekeys {}),
    }
}

fn v5_queue_body(r: &ToDeviceRequest) -> Body {
    use to_device_request::Body as In;
    match r.body.as_ref().expect("test request body") {
        In::Send(v) => Body::SendToDevice(v5::SendToDevice {
            recipient_account_id: v.recipient_account_id.clone(),
            recipient_device_id: v.recipient_device_id.clone(),
            algorithm: v.algorithm.clone(),
            message_type: v.message_type,
            ciphertext: v.ciphertext.clone(),
        }),
        In::Pull(v) => Body::PullToDevice(v5::PullToDevice { limit: v.limit }),
        In::Ack(v) => Body::AckToDevice(v5::AckToDevice {
            delivery_ids: v.delivery_ids.clone(),
        }),
    }
}

fn v5_blob_body(r: &OpaqueBlobRequest) -> Body {
    use opaque_blob_request::Body as In;
    match r.body.as_ref().expect("test request body") {
        In::Put(v) => Body::PutBlob(v5::PutBlob {
            key: v.key.clone(),
            ciphertext: v.ciphertext.clone(),
        }),
        In::Get(v) => Body::GetBlob(v5::GetBlob { key: v.key.clone() }),
        In::Delete(v) => Body::DeleteBlob(v5::DeleteBlob {
            key: v.key.clone(),
        }),
    }
}

fn internal_device(d: v5::PublicDevice) -> PublicDevice {
    PublicDevice {
        account_id: d.account_id,
        device_id: d.device_id,
        bundle: d.bundle.map(|b| DeviceBundle {
            identity_ed25519: b.identity_ed25519,
            identity_curve25519: b.identity_curve25519,
        }),
    }
}

fn internal_prekey(k: v5::PublicPrekey) -> PublicPrekey {
    PublicPrekey {
        key_id: k.key_id,
        key: k.key,
    }
}

fn error_outcome(e: v5::Error) -> device_result::Outcome {
    device_result::Outcome::Error(StorageError {
        code: e.code,
        message: e.message,
    })
}

pub fn into_device_result(r: &DeviceRequest, frame: ServerFrame) -> DeviceResult {
    use device_request::Body as In;
    let request_id = r.request_id.clone();
    let outcome = match frame.body {
        Some(Out::Error(e)) => Some(error_outcome(e)),
        Some(body) => match (r.body.as_ref(), body) {
            (Some(In::Register(_)), Out::RegisterDeviceResult(x)) => {
                Some(device_result::Outcome::Result(DeviceReply {
                    body: Some(device_reply::Body::Register(DeviceRegisterReply {
                        device: x.device.map(internal_device),
                    })),
                }))
            }
            (Some(In::List(_)), Out::ListDevicesResult(x)) => {
                Some(device_result::Outcome::Result(DeviceReply {
                    body: Some(device_reply::Body::List(DeviceListReply {
                        devices: x.devices.into_iter().map(internal_device).collect(),
                    })),
                }))
            }
            (Some(In::PublishPrekeys(_)), Out::PublishPrekeysResult(x)) => {
                Some(device_result::Outcome::Result(DeviceReply {
                    body: Some(device_reply::Body::PublishPrekeys(
                        DevicePublishPrekeysReply {
                            available: x.available,
                        },
                    )),
                }))
            }
            (Some(In::ClaimPrekey(_)), Out::ClaimPrekeyResult(x)) => {
                Some(device_result::Outcome::Result(DeviceReply {
                    body: Some(device_reply::Body::ClaimPrekey(DeviceClaimPrekeyReply {
                        device: x.device.map(internal_device),
                        prekey: x.prekey.map(internal_prekey),
                    })),
                }))
            }
            (Some(In::PrekeyCount(_)), Out::CountPrekeysResult(x)) => {
                Some(device_result::Outcome::Result(DeviceReply {
                    body: Some(device_reply::Body::PrekeyCount(
                        DevicePrekeyCountReply {
                            available: x.available,
                        },
                    )),
                }))
            }
            (_, body) => panic!("unexpected device response: {body:?}"),
        },
        None => panic!("empty device response"),
    };
    DeviceResult {
        request_id,
        outcome,
    }
}

pub fn into_queue_result(r: &ToDeviceRequest, frame: ServerFrame) -> ToDeviceResult {
    use to_device_request::Body as In;
    let outcome = match frame.body {
        Some(Out::Error(e)) => Some(to_device_result::Outcome::Error(StorageError {
            code: e.code,
            message: e.message,
        })),
        Some(body) => match (r.body.as_ref(), body) {
            (Some(In::Send(_)), Out::SendToDeviceResult(x)) => {
                Some(to_device_result::Outcome::Result(ToDeviceReply {
                    body: Some(to_device_reply::Body::Send(ToDeviceSendReply {
                        delivery_id: x.delivery_id,
                        ordinal: x.ordinal,
                    })),
                }))
            }
            (Some(In::Pull(_)), Out::PullToDeviceResult(x)) => {
                Some(to_device_result::Outcome::Result(ToDeviceReply {
                    body: Some(to_device_reply::Body::Pull(ToDevicePullReply {
                        messages: x
                            .messages
                            .into_iter()
                            .map(|m| ToDeviceEnvelope {
                                delivery_id: m.delivery_id,
                                ordinal: m.ordinal,
                                sender_account_id: m.sender_account_id,
                                sender_device_id: m.sender_device_id,
                                sender_key: m.sender_key,
                                algorithm: m.algorithm,
                                message_type: m.message_type,
                                ciphertext: m.ciphertext,
                            })
                            .collect(),
                        has_more: x.has_more,
                    })),
                }))
            }
            (Some(In::Ack(_)), Out::AckToDeviceResult(x)) => {
                Some(to_device_result::Outcome::Result(ToDeviceReply {
                    body: Some(to_device_reply::Body::Ack(ToDeviceAckReply {
                        removed: x.removed,
                    })),
                }))
            }
            (_, body) => panic!("unexpected queue response: {body:?}"),
        },
        None => panic!("empty queue response"),
    };
    ToDeviceResult {
        request_id: r.request_id.clone(),
        outcome,
    }
}

pub fn into_blob_result(r: &OpaqueBlobRequest, frame: ServerFrame) -> OpaqueBlobResult {
    use opaque_blob_request::Body as In;
    let outcome = match frame.body {
        Some(Out::Error(e)) => Some(opaque_blob_result::Outcome::Error(StorageError {
            code: e.code,
            message: e.message,
        })),
        Some(body) => match (r.body.as_ref(), body) {
            (Some(In::Put(_)), Out::PutBlobResult(x)) => {
                Some(opaque_blob_result::Outcome::Result(OpaqueBlobReply {
                    body: Some(opaque_blob_reply::Body::Put(OpaqueBlobPutReply {
                        key: x.key,
                    })),
                }))
            }
            (Some(In::Get(_)), Out::GetBlobResult(x)) => {
                Some(opaque_blob_result::Outcome::Result(OpaqueBlobReply {
                    body: Some(opaque_blob_reply::Body::Get(OpaqueBlobGetReply {
                        key: x.key,
                        ciphertext: x.ciphertext,
                    })),
                }))
            }
            (Some(In::Delete(_)), Out::DeleteBlobResult(x)) => {
                Some(opaque_blob_result::Outcome::Result(OpaqueBlobReply {
                    body: Some(opaque_blob_reply::Body::Delete(OpaqueBlobDeleteReply {
                        key: x.key,
                        removed: x.removed,
                    })),
                }))
            }
            (_, body) => panic!("unexpected blob response: {body:?}"),
        },
        None => panic!("empty blob response"),
    };
    OpaqueBlobResult {
        request_id: r.request_id.clone(),
        outcome,
    }
}

pub fn device_body(r: &DeviceRequest) -> Body {
    v5_device_body(r)
}
pub fn queue_body(r: &ToDeviceRequest) -> Body {
    v5_queue_body(r)
}
pub fn blob_body(r: &OpaqueBlobRequest) -> Body {
    v5_blob_body(r)
}
pub fn client_frame(request_id: u64, body: Body) -> ClientFrame {
    ClientFrame {
        request_id,
        body: Some(body),
    }
}

/// Encode one ClientFrame body field with extra unknown protobuf tags appended.
pub fn frame_with_extra<T: prost::Message>(
    request_id: u64,
    field: u32,
    message: &T,
    extra: &[u8],
) -> ClientFrame {
    use prost::Message;
    let mut body = message.encode_to_vec();
    body.extend_from_slice(extra);
    let mut raw = Vec::new();
    prost::encoding::encode_key(1, prost::encoding::WireType::Varint, &mut raw);
    prost::encoding::encode_varint(request_id, &mut raw);
    prost::encoding::encode_key(
        field,
        prost::encoding::WireType::LengthDelimited,
        &mut raw,
    );
    prost::encoding::encode_varint(body.len() as u64, &mut raw);
    raw.extend_from_slice(&body);
    ClientFrame::decode(raw.as_slice()).unwrap()
}
