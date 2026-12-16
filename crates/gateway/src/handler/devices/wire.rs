//! Thin conversion between LNEx v5 bodies and the bounded internal device model.
use crate::{
    domain::storage::phase1 as store,
    net::outbound::ServerMessage,
    proto::v5::{self, client_frame::Body},
};

/// Map the frame's nonzero request id to the storage idempotency key. This is a
/// deterministic 1:1 mapping, so a retried request id replays the same receipt.
pub(crate) fn request_id(id: u64) -> String {
    uuid::Uuid::from_u128(u128::from(id)).to_string()
}

pub(super) fn is_device_body(body: &Body) -> bool {
    matches!(
        body,
        Body::RegisterDevice(_)
            | Body::ListDevices(_)
            | Body::PublishPrekeys(_)
            | Body::ClaimPrekey(_)
            | Body::CountPrekeys(_)
            | Body::SendToDevice(_)
            | Body::PullToDevice(_)
            | Body::AckToDevice(_)
            | Body::PutBlob(_)
            | Body::GetBlob(_)
            | Body::DeleteBlob(_)
    )
}

pub(super) enum Request {
    Device(store::DeviceRequest),
    Queue(store::ToDeviceRequest),
    Blob(store::OpaqueBlobRequest),
}

impl Request {
    pub(super) fn parse(frame_id: u64, body: Body) -> Option<Self> {
        let id = request_id(frame_id);
        match body {
            Body::RegisterDevice(v5::RegisterDevice { bundle }) => Some(device(
                id,
                store::device_request::Body::Register(store::DeviceRegister {
                    bundle: bundle.map(from_bundle),
                }),
            )),
            Body::ListDevices(v5::ListDevices { account_id }) => Some(device(
                id,
                store::device_request::Body::List(store::DeviceList { account_id }),
            )),
            Body::PublishPrekeys(v5::PublishPrekeys { prekeys }) => Some(device(
                id,
                store::device_request::Body::PublishPrekeys(store::DevicePublishPrekeys {
                    prekeys: prekeys.into_iter().map(from_prekey).collect(),
                }),
            )),
            Body::ClaimPrekey(v5::ClaimPrekey {
                account_id,
                device_id,
            }) => Some(device(
                id,
                store::device_request::Body::ClaimPrekey(store::DeviceClaimPrekey {
                    account_id,
                    device_id,
                }),
            )),
            Body::CountPrekeys(v5::CountPrekeys {}) => Some(device(
                id,
                store::device_request::Body::PrekeyCount(store::DevicePrekeyCount {}),
            )),
            Body::SendToDevice(v5::SendToDevice {
                recipient_account_id,
                recipient_device_id,
                algorithm,
                message_type,
                ciphertext,
            }) => Some(Self::Queue(store::ToDeviceRequest {
                request_id: id,
                body: Some(store::to_device_request::Body::Send(store::ToDeviceSend {
                    recipient_account_id,
                    recipient_device_id,
                    algorithm,
                    message_type,
                    ciphertext,
                })),
            })),
            Body::PullToDevice(v5::PullToDevice { limit }) => {
                Some(Self::Queue(store::ToDeviceRequest {
                    request_id: id,
                    body: Some(store::to_device_request::Body::Pull(store::ToDevicePull {
                        limit,
                    })),
                }))
            }
            Body::AckToDevice(v5::AckToDevice { delivery_ids }) => {
                Some(Self::Queue(store::ToDeviceRequest {
                    request_id: id,
                    body: Some(store::to_device_request::Body::Ack(store::ToDeviceAck {
                        delivery_ids,
                    })),
                }))
            }
            Body::PutBlob(v5::PutBlob { key, ciphertext }) => {
                Some(Self::Blob(store::OpaqueBlobRequest {
                    request_id: id,
                    body: Some(store::opaque_blob_request::Body::Put(
                        store::OpaqueBlobPut { key, ciphertext },
                    )),
                }))
            }
            Body::GetBlob(v5::GetBlob { key }) => Some(Self::Blob(store::OpaqueBlobRequest {
                request_id: id,
                body: Some(store::opaque_blob_request::Body::Get(
                    store::OpaqueBlobGet { key },
                )),
            })),
            Body::DeleteBlob(v5::DeleteBlob { key }) => {
                Some(Self::Blob(store::OpaqueBlobRequest {
                    request_id: id,
                    body: Some(store::opaque_blob_request::Body::Delete(
                        store::OpaqueBlobDelete { key },
                    )),
                }))
            }
            _ => None,
        }
    }
}

fn device(id: String, body: store::device_request::Body) -> Request {
    Request::Device(store::DeviceRequest {
        request_id: id,
        body: Some(body),
    })
}
fn from_bundle(b: v5::DeviceBundle) -> store::DeviceBundle {
    store::DeviceBundle {
        identity_ed25519: b.identity_ed25519,
        identity_curve25519: b.identity_curve25519,
    }
}
fn from_prekey(k: v5::PublicPrekey) -> store::PublicPrekey {
    store::PublicPrekey {
        key_id: k.key_id,
        key: k.key,
    }
}
fn to_device(d: store::PublicDevice) -> v5::PublicDevice {
    v5::PublicDevice {
        account_id: d.account_id,
        device_id: d.device_id,
        bundle: d.bundle.map(|b| v5::DeviceBundle {
            identity_ed25519: b.identity_ed25519,
            identity_curve25519: b.identity_curve25519,
        }),
    }
}
fn to_prekey(k: store::PublicPrekey) -> v5::PublicPrekey {
    v5::PublicPrekey {
        key_id: k.key_id,
        key: k.key,
    }
}

pub(super) fn device_response(reply: store::DeviceReply) -> Option<ServerMessage> {
    use store::device_reply::Body as In;
    Some(match reply.body? {
        In::Register(r) => ServerMessage::RegisterDeviceResult(v5::RegisterDeviceResult {
            device: r.device.map(to_device),
        }),
        In::List(r) => ServerMessage::ListDevicesResult(v5::ListDevicesResult {
            devices: r.devices.into_iter().map(to_device).collect(),
        }),
        In::PublishPrekeys(r) => ServerMessage::PublishPrekeysResult(v5::PublishPrekeysResult {
            available: r.available,
        }),
        In::ClaimPrekey(r) => ServerMessage::ClaimPrekeyResult(v5::ClaimPrekeyResult {
            device: r.device.map(to_device),
            prekey: r.prekey.map(to_prekey),
        }),
        In::PrekeyCount(r) => ServerMessage::CountPrekeysResult(v5::CountPrekeysResult {
            available: r.available,
        }),
    })
}

pub(super) fn queue_response(reply: store::ToDeviceReply) -> Option<ServerMessage> {
    use store::to_device_reply::Body as In;
    Some(match reply.body? {
        In::Send(r) => ServerMessage::SendToDeviceResult(v5::SendToDeviceResult {
            delivery_id: r.delivery_id,
            ordinal: r.ordinal,
        }),
        In::Pull(r) => ServerMessage::PullToDeviceResult(v5::PullToDeviceResult {
            messages: r.messages.into_iter().map(to_envelope).collect(),
            has_more: r.has_more,
        }),
        In::Ack(r) => {
            ServerMessage::AckToDeviceResult(v5::AckToDeviceResult { removed: r.removed })
        }
    })
}

fn to_envelope(e: store::ToDeviceEnvelope) -> v5::ToDeviceEnvelope {
    v5::ToDeviceEnvelope {
        delivery_id: e.delivery_id,
        ordinal: e.ordinal,
        sender_account_id: e.sender_account_id,
        sender_device_id: e.sender_device_id,
        sender_key: e.sender_key,
        algorithm: e.algorithm,
        message_type: e.message_type,
        ciphertext: e.ciphertext,
    }
}

pub(super) fn blob_response(reply: store::OpaqueBlobReply) -> Option<ServerMessage> {
    use store::opaque_blob_reply::Body as In;
    Some(match reply.body? {
        In::Put(r) => ServerMessage::PutBlobResult(v5::PutBlobResult { key: r.key }),
        In::Get(r) => ServerMessage::GetBlobResult(v5::GetBlobResult {
            key: r.key,
            ciphertext: r.ciphertext,
        }),
        In::Delete(r) => ServerMessage::DeleteBlobResult(v5::DeleteBlobResult {
            key: r.key,
            removed: r.removed,
        }),
    })
}

pub(super) fn error_frame(error: store::StorageError) -> ServerMessage {
    ServerMessage::ErrorV5(v5::Error {
        code: v5::codes::from_phase1(error.code) as i32,
        message: error.message.chars().take(256).collect(),
        retry_after_ms: 0,
        protocol_min: 0,
        protocol_max: 0,
    })
}
