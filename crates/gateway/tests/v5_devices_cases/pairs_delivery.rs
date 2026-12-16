use crate::{
    db,
    support::{Fixture, fixture, send, stop},
};
use std::sync::Arc;
use vnox_gateway::{
    central::Issuer,
    proto::v5::{self, Capability, client_frame::Body, server_frame::Body as Out},
};

const CAPS: [Capability; 1] = [Capability::DeviceDelivery];

async fn start() -> Fixture {
    fixture(CAPS.to_vec(), false).await
}
#[tokio::test]
async fn send_to_device_pair_echoes_request_id() {
    let f = start().await;
    let target = db::actor(&db::account(), 2);
    db::register(&f.state.storage, &f.actor).await;
    db::register(&f.state.storage, &target).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        107,
        Body::SendToDevice(v5::SendToDevice {
            recipient_account_id: target.account_id.clone(),
            recipient_device_id: target.device_id.clone(),
            algorithm: "ln.encryption.olm.v1".into(),
            message_type: 1,
            ciphertext: vec![7; 16],
        }),
    )
    .await;
    let Some(Out::SendToDeviceResult(r)) = frame.body else {
        panic!("expected SendToDeviceResult");
    };
    assert!(uuid::Uuid::parse_str(&r.delivery_id).is_ok());
    assert_eq!(r.ordinal, "1");
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn pull_to_device_pair_echoes_request_id() {
    let f = start().await;
    let sender = db::actor(&db::account(), 2);
    db::register(&f.state.storage, &f.actor).await;
    db::register(&f.state.storage, &sender).await;
    let queued = db::send(&f.actor, 16);
    f.state
        .storage
        .phase1_to_device(&sender, &queued)
        .await
        .unwrap();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        108,
        Body::PullToDevice(v5::PullToDevice { limit: 16 }),
    )
    .await;
    let Some(Out::PullToDeviceResult(r)) = frame.body else {
        panic!("expected PullToDeviceResult");
    };
    assert!(!r.has_more);
    assert_eq!(r.messages.len(), 1);
    let m = &r.messages[0];
    assert_eq!(m.sender_account_id, sender.account_id);
    assert_eq!(m.sender_device_id, sender.device_id);
    assert_eq!(m.sender_key, vec![2; 32]);
    assert_eq!(m.ciphertext, vec![7; 16]);
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn ack_to_device_pair_echoes_request_id() {
    let f = start().await;
    let sender = db::actor(&db::account(), 2);
    db::register(&f.state.storage, &f.actor).await;
    db::register(&f.state.storage, &sender).await;
    let queued = db::send(&f.actor, 1);
    f.state
        .storage
        .phase1_to_device(&sender, &queued)
        .await
        .unwrap();
    let id = db::pull(&f.state.storage, &f.actor)
        .await
        .messages
        .remove(0)
        .delivery_id;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        109,
        Body::AckToDevice(v5::AckToDevice {
            delivery_ids: vec![id],
        }),
    )
    .await;
    let Some(Out::AckToDeviceResult(r)) = frame.body else {
        panic!("expected AckToDeviceResult");
    };
    assert_eq!(r.removed, 1);
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn put_blob_pair_echoes_request_id() {
    let f = start().await;
    db::register(&f.state.storage, &f.actor).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        110,
        Body::PutBlob(v5::PutBlob {
            key: "k".into(),
            ciphertext: vec![5; 8],
        }),
    )
    .await;
    let Some(Out::PutBlobResult(r)) = frame.body else {
        panic!("expected PutBlobResult");
    };
    assert_eq!(r.key, "k");
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn get_blob_pair_echoes_request_id() {
    let f = start().await;
    db::register(&f.state.storage, &f.actor).await;
    f.state
        .storage
        .phase1_blob(&f.actor, &db::blob("k", 8))
        .await
        .unwrap();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        111,
        Body::GetBlob(v5::GetBlob { key: "k".into() }),
    )
    .await;
    let Some(Out::GetBlobResult(r)) = frame.body else {
        panic!("expected GetBlobResult");
    };
    assert_eq!(r.key, "k");
    assert_eq!(r.ciphertext, vec![9; 8]);
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn delete_blob_pair_echoes_request_id() {
    let f = start().await;
    db::register(&f.state.storage, &f.actor).await;
    f.state
        .storage
        .phase1_blob(&f.actor, &db::blob("k", 8))
        .await
        .unwrap();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        112,
        Body::DeleteBlob(v5::DeleteBlob { key: "k".into() }),
    )
    .await;
    let Some(Out::DeleteBlobResult(r)) = frame.body else {
        panic!("expected DeleteBlobResult");
    };
    assert_eq!(r.key, "k");
    assert!(r.removed);
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn bind_invite_pair_needs_no_capability_and_echoes_request_id() {
    let mut f = fixture(Vec::new(), false).await;
    let issuer_dir = std::env::temp_dir().join(format!("vnox-v5-issuer-{}", uuid::Uuid::new_v4()));
    let issuer = Arc::new(Issuer::load_or_create(&issuer_dir).unwrap());
    f.state.central_issuer = Some(issuer);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let invite = f
        .state
        .storage
        .create_central_invite(Some("alice".into()), 600, now)
        .await
        .unwrap();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        113,
        Body::BindInvite(v5::BindInvite {
            code: invite.code,
            device_public_key: vec![9; 32],
        }),
    )
    .await;
    let Some(Out::BindInviteResult(r)) = frame.body else {
        panic!("expected BindInviteResult");
    };
    assert!(uuid::Uuid::parse_str(&r.account_id).is_ok());
    let proof: serde_json::Value = serde_json::from_slice(&r.account_proof).unwrap();
    assert!(proof["claims"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(proof["signature"].as_str().is_some_and(|s| !s.is_empty()));
    stop(task, peer).await;
    f.cleanup().await;
    std::fs::remove_dir_all(issuer_dir).unwrap();
}

#[tokio::test]
async fn get_media_session_pair_echoes_request_id() {
    let f = fixture(vec![Capability::LivekitVoice], true).await;
    f.join_voice("chan-1").await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        114,
        Body::GetMediaSession(v5::GetMediaSession {
            channel_id: "chan-1".into(),
        }),
    )
    .await;
    let Some(Out::MediaSession(r)) = frame.body else {
        panic!("expected MediaSession");
    };
    assert_eq!(r.channel_id, "chan-1");
    assert_eq!(r.url, "wss://[2001:db8::1]:7880");
    assert_eq!(r.room, "voice-chan-1");
    assert_eq!(r.participant_identity, f.actor.device_id);
    assert_eq!(r.generation, 1);
    assert!(r.expires_at > 0);
    assert_eq!(r.token.split('.').count(), 3);
    stop(task, peer).await;
    f.cleanup().await;
}
