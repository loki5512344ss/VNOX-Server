use crate::{
    db,
    support::{error_code, fixture, ping, send, stop},
};
use vnox_gateway::proto::v5::{self, Capability, ErrorCode, client_frame::Body};

const CAPS: [Capability; 1] = [Capability::DeviceDelivery];

#[tokio::test]
async fn claim_without_prekeys_is_top_level_conflict_with_request_id() {
    let f = fixture(CAPS.to_vec(), false).await;
    let target = db::actor(&db::account(), 2);
    db::register(&f.state.storage, &f.actor).await;
    db::register(&f.state.storage, &target).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        201,
        Body::ClaimPrekey(v5::ClaimPrekey {
            account_id: target.account_id.clone(),
            device_id: target.device_id.clone(),
        }),
    )
    .await;
    assert_eq!(error_code(frame), ErrorCode::Conflict);
    ping(&mut peer, 202).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn claiming_a_foreign_device_is_top_level_not_found() {
    let f = fixture(CAPS.to_vec(), false).await;
    let other = db::actor(&db::account(), 2);
    db::register(&f.state.storage, &f.actor).await;
    db::register(&f.state.storage, &other).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        203,
        Body::ClaimPrekey(v5::ClaimPrekey {
            account_id: f.actor.account_id.clone(),
            device_id: other.device_id.clone(),
        }),
    )
    .await;
    assert_eq!(error_code(frame), ErrorCode::NotFound);
    ping(&mut peer, 204).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn device_body_without_capability_is_rejected_and_connection_stays_alive() {
    let f = fixture(Vec::new(), false).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        205,
        Body::RegisterDevice(v5::RegisterDevice { bundle: None }),
    )
    .await;
    assert_eq!(error_code(frame), ErrorCode::CapabilityRequired);
    ping(&mut peer, 206).await;
    assert_eq!(
        db::scalar(&f.state.storage, "SELECT COUNT(*) FROM lnex_devices").await,
        0
    );
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn media_session_without_livekit_capability_is_rejected_and_connection_stays_alive() {
    let f = fixture(Vec::new(), true).await;
    f.join_voice("chan-1").await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        207,
        Body::GetMediaSession(v5::GetMediaSession {
            channel_id: "chan-1".into(),
        }),
    )
    .await;
    assert_eq!(error_code(frame), ErrorCode::CapabilityRequired);
    ping(&mut peer, 208).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn removed_legacy_group_ids_answer_not_supported_and_connection_stays_alive() {
    let f = fixture(CAPS.to_vec(), false).await;
    let (task, mut peer) = f.connect();
    for packet_id in 0x0250u32..=0x0259 {
        let request_id = 400 + u64::from(packet_id);
        let frame = send(
            &mut peer,
            request_id,
            Body::Legacy(v5::LegacyPacket {
                packet_id,
                payload: vec![10, 2, b'{', b'}'],
            }),
        )
        .await;
        assert_eq!(
            error_code(frame),
            ErrorCode::NotSupported,
            "legacy packet 0x{packet_id:04x}"
        );
    }
    ping(&mut peer, 500).await;
    assert_eq!(
        db::scalar(&f.state.storage, "SELECT COUNT(*) FROM lnex_devices").await,
        0
    );
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn bind_invite_error_is_top_level_with_request_id_and_connection_alive() {
    let f = fixture(Vec::new(), false).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        209,
        Body::BindInvite(v5::BindInvite {
            code: "not-a-valid-code".into(),
            device_public_key: vec![1; 32],
        }),
    )
    .await;
    assert_eq!(error_code(frame), ErrorCode::InvalidRequest);
    ping(&mut peer, 210).await;
    stop(task, peer).await;
    f.cleanup().await;
}
