use crate::support::{error_of, fixture, ping, send, stop};
use vnox_gateway::proto::v5::{self, Capability, ErrorCode, ForumOperation, client_frame::Body};

#[tokio::test]
async fn request_error_is_top_level_with_echo_and_connection_alive() {
    let f = fixture(vec![]).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        501,
        Body::CreateGuild(v5::CreateGuild { name: "x".into() }),
    )
    .await;
    let error = error_of(frame);
    assert_eq!(error.code, ErrorCode::InvalidRequest as i32);
    assert!(!error.message.is_empty());
    ping(&mut peer, 502).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn profile_and_forum_failures_are_top_level_with_request_id() {
    let f = fixture(vec![Capability::LiveProfiles, Capability::Forums]).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        503,
        Body::UpdateProfile(v5::UpdateProfile {
            account_proof: vec![1, 2, 3],
        }),
    )
    .await;
    assert_eq!(error_of(frame).code, ErrorCode::AuthFailed as i32);
    let frame = send(
        &mut peer,
        504,
        Body::ManageForum(v5::ManageForum {
            operation: 99,
            channel_id: "forum".into(),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(error_of(frame).code, ErrorCode::InvalidRequest as i32);
    ping(&mut peer, 505).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn content_requests_without_capability_get_capability_required() {
    let f = fixture(vec![]).await;
    let (task, mut peer) = f.connect();
    for (request_id, body) in [
        (
            510,
            Body::UpdateProfile(v5::UpdateProfile {
                account_proof: vec![],
            }),
        ),
        (
            511,
            Body::UpdateNodeSettings(v5::UpdateNodeSettings {
                update: false,
                ..Default::default()
            }),
        ),
        (
            512,
            Body::ManageForum(v5::ManageForum {
                operation: ForumOperation::List as i32,
                channel_id: "forum".into(),
                ..Default::default()
            }),
        ),
    ] {
        let frame = send(&mut peer, request_id, body).await;
        assert_eq!(error_of(frame).code, ErrorCode::CapabilityRequired as i32);
    }
    ping(&mut peer, 513).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn removed_legacy_content_packet_ids_answer_not_supported_and_stay_alive() {
    let f = fixture(vec![]).await;
    let (task, mut peer) = f.connect();
    let ids = (0x0100u32..=0x0113)
        .chain([0x0012, 0x0042, 0x0043, 0x00FF, 0x0180, 0x0181])
        .chain(0x0200u32..=0x0206)
        .chain(0x0220u32..=0x0222)
        .chain(0x0230u32..=0x0232)
        .chain(0x0240u32..=0x0242);
    for (offset, packet_id) in ids.enumerate() {
        let request_id = 600 + offset as u64;
        let frame = send(
            &mut peer,
            request_id,
            Body::Legacy(v5::LegacyPacket {
                packet_id,
                payload: vec![10, 0],
            }),
        )
        .await;
        assert_eq!(
            error_of(frame).code,
            ErrorCode::NotSupported as i32,
            "legacy packet 0x{packet_id:04x}"
        );
    }
    ping(&mut peer, 700).await;
    stop(task, peer).await;
    f.cleanup().await;
}
