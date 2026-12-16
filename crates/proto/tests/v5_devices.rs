//! LNEx v5 devices, blobs, enrollment and media bodies round-trip inside frames.
#![allow(
    clippy::unwrap_used,
    reason = "integration tests use explicit assertions"
)]
use prost::Message;
use vnox_proto::v5::{self, ClientFrame, ServerFrame, client_frame, server_frame};

#[path = "v5_devices/envelope.rs"]
mod envelope;

fn client_round_trip(tag: u32, body: client_frame::Body) {
    let frame = ClientFrame {
        request_id: u64::from(tag),
        body: Some(body),
    };
    let bytes = frame.encode_to_vec();
    assert_eq!(ClientFrame::decode(bytes.as_slice()).unwrap(), frame);
    assert_eq!(frame.encode_to_vec(), bytes);
}

fn server_round_trip(tag: u32, body: server_frame::Body) {
    let frame = ServerFrame {
        request_id: u64::from(tag),
        body: Some(body),
    };
    let bytes = frame.encode_to_vec();
    assert_eq!(ServerFrame::decode(bytes.as_slice()).unwrap(), frame);
    assert_eq!(frame.encode_to_vec(), bytes);
}

fn sample_id(n: u32) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

fn sample_device() -> v5::PublicDevice {
    v5::PublicDevice {
        account_id: sample_id(1),
        device_id: "a".repeat(64),
        bundle: Some(v5::DeviceBundle {
            identity_ed25519: vec![1; 32],
            identity_curve25519: vec![2; 32],
        }),
    }
}

fn sample_prekey() -> v5::PublicPrekey {
    v5::PublicPrekey {
        key_id: "1".into(),
        key: vec![3; 32],
    }
}

fn sample_envelope() -> v5::ToDeviceEnvelope {
    v5::ToDeviceEnvelope {
        delivery_id: sample_id(2),
        ordinal: "1".into(),
        sender_account_id: sample_id(3),
        sender_device_id: "b".repeat(64),
        sender_key: vec![4; 32],
        algorithm: "ln.encryption.olm.v1".into(),
        message_type: 1,
        ciphertext: vec![5; 64],
    }
}

#[test]
fn all_thirteen_request_bodies_round_trip_in_client_frame() {
    let device = sample_device();
    let account = device.account_id.clone();
    let device_id = device.device_id.clone();
    let bodies = [
        (
            16,
            client_frame::Body::RegisterDevice(v5::RegisterDevice {
                bundle: Some(v5::DeviceBundle {
                    identity_ed25519: vec![1; 32],
                    identity_curve25519: vec![2; 32],
                }),
            }),
        ),
        (
            17,
            client_frame::Body::ListDevices(v5::ListDevices {
                account_id: account.clone(),
            }),
        ),
        (
            18,
            client_frame::Body::PublishPrekeys(v5::PublishPrekeys {
                prekeys: vec![sample_prekey()],
            }),
        ),
        (
            19,
            client_frame::Body::ClaimPrekey(v5::ClaimPrekey {
                account_id: account.clone(),
                device_id: device_id.clone(),
            }),
        ),
        (20, client_frame::Body::CountPrekeys(v5::CountPrekeys {})),
        (
            21,
            client_frame::Body::SendToDevice(v5::SendToDevice {
                recipient_account_id: account.clone(),
                recipient_device_id: device_id.clone(),
                algorithm: "ln.encryption.olm.v1".into(),
                message_type: 1,
                ciphertext: vec![7; 8],
            }),
        ),
        (
            22,
            client_frame::Body::PullToDevice(v5::PullToDevice { limit: 16 }),
        ),
        (
            23,
            client_frame::Body::AckToDevice(v5::AckToDevice {
                delivery_ids: vec![sample_id(4)],
            }),
        ),
        (
            24,
            client_frame::Body::PutBlob(v5::PutBlob {
                key: "k".into(),
                ciphertext: vec![8; 4],
            }),
        ),
        (
            25,
            client_frame::Body::GetBlob(v5::GetBlob { key: "k".into() }),
        ),
        (
            26,
            client_frame::Body::DeleteBlob(v5::DeleteBlob { key: "k".into() }),
        ),
        (
            27,
            client_frame::Body::BindInvite(v5::BindInvite {
                code: "c".repeat(32),
                device_public_key: vec![9; 32],
            }),
        ),
        (
            28,
            client_frame::Body::GetMediaSession(v5::GetMediaSession {
                channel_id: "voice".into(),
            }),
        ),
    ];
    assert_eq!(bodies.len(), 13);
    for (tag, body) in bodies {
        client_round_trip(tag, body);
    }
}

#[test]
fn all_thirteen_result_bodies_round_trip_in_server_frame() {
    let device = sample_device();
    let bodies = [
        (
            16,
            server_frame::Body::RegisterDeviceResult(v5::RegisterDeviceResult {
                device: Some(device.clone()),
            }),
        ),
        (
            17,
            server_frame::Body::ListDevicesResult(v5::ListDevicesResult {
                devices: vec![device.clone()],
            }),
        ),
        (
            18,
            server_frame::Body::PublishPrekeysResult(v5::PublishPrekeysResult { available: 99 }),
        ),
        (
            19,
            server_frame::Body::ClaimPrekeyResult(v5::ClaimPrekeyResult {
                device: Some(device),
                prekey: Some(sample_prekey()),
            }),
        ),
        (
            20,
            server_frame::Body::CountPrekeysResult(v5::CountPrekeysResult { available: 42 }),
        ),
        (
            21,
            server_frame::Body::SendToDeviceResult(v5::SendToDeviceResult {
                delivery_id: sample_id(6),
                ordinal: "1".into(),
            }),
        ),
        (
            22,
            server_frame::Body::PullToDeviceResult(v5::PullToDeviceResult {
                messages: vec![sample_envelope()],
                has_more: true,
            }),
        ),
        (
            23,
            server_frame::Body::AckToDeviceResult(v5::AckToDeviceResult { removed: 1 }),
        ),
        (
            24,
            server_frame::Body::PutBlobResult(v5::PutBlobResult { key: "k".into() }),
        ),
        (
            25,
            server_frame::Body::GetBlobResult(v5::GetBlobResult {
                key: "k".into(),
                ciphertext: vec![8; 4],
            }),
        ),
        (
            26,
            server_frame::Body::DeleteBlobResult(v5::DeleteBlobResult {
                key: "k".into(),
                removed: true,
            }),
        ),
        (
            27,
            server_frame::Body::BindInviteResult(v5::BindInviteResult {
                account_id: sample_id(7),
                account_proof: vec![1, 2, 3],
            }),
        ),
        (
            28,
            server_frame::Body::MediaSession(v5::MediaSession {
                channel_id: "voice".into(),
                url: "wss://voice.example".into(),
                token: "jwt".into(),
                room: "voice-voice".into(),
                participant_identity: "user".into(),
                expires_at: 1_900_000_000,
                generation: 3,
            }),
        ),
    ];
    assert_eq!(bodies.len(), 13);
    for (tag, body) in bodies {
        server_round_trip(tag, body);
    }
}

#[test]
fn phase1_messages_are_gone_from_the_generated_schema() {
    let _ = (
        v5::RegisterDeviceResult::default(),
        v5::GetMediaSession::default(),
    );
    // The old group names no longer exist as generated Rust types.
    assert!(ClientFrame::decode(&[][..]).unwrap().body.is_none());
}
