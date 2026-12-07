#[path = "../phase1_handler_support/mod.rs"]
mod phase1_handler_support;
use phase1_handler_support::*;
use prost::Message;
use vnox_gateway::proto::*;

#[path = "../phase1_dispatch_cases/budgets.rs"]
mod budgets;

#[path = "../phase1_dispatch_cases/framing.rs"]
mod framing;

#[path = "../phase1_dispatch_cases/legacy.rs"]
mod legacy;

#[path = "../phase1_dispatch_cases/reconnect.rs"]
mod reconnect;

#[tokio::test]
async fn all_request_dispatch_arms_and_client_results_are_nonfatal() {
    let (storage, path) = db::database().await;
    let state = state(storage).await;
    let a = db::actor(&db::account(), 100);
    let sid = admit(&state, &a).await;
    let mut w = Wire::new();
    w.features(&state, &sid, true).await;
    d_ok(w.device(&state, &sid, &registration(), true).await);
    q_ok(w.queue(&state, &sid, &db::send(&a, 16), true).await);
    b_ok(w.blob(&state, &sid, &db::blob("dispatch", 16), true).await);
    for pid in [
        PacketId::DeviceResult,
        PacketId::ToDeviceResult,
        PacketId::OpaqueBlobResult,
    ] {
        let (got, b) = w
            .call(&state, &sid, pid, &registration().encode_to_vec(), true)
            .await;
        assert_eq!(got, PacketId::Error);
        assert_eq!(
            ErrorPayload::decode(b.as_slice()).unwrap().code,
            ErrorCode::InvalidPacket as u32
        );
        w.ping(&state, &sid).await;
    }
    assert_eq!(
        db::scalar(&state.storage, "SELECT COUNT(*) FROM lnex_devices").await,
        1
    );
    assert_eq!(
        db::scalar(&state.storage, "SELECT COUNT(*) FROM lnex_to_device").await,
        1
    );
    assert_eq!(
        db::scalar(&state.storage, "SELECT COUNT(*) FROM lnex_blobs").await,
        1
    );
    // Invalid UUID correlation must not be echoed, including through dispatch.
    let (got, b) = w
        .call(
            &state,
            &sid,
            PacketId::DeviceRequest,
            &DeviceRequest {
                request_id: "not-a-uuid".into(),
                body: None,
            }
            .encode_to_vec(),
            true,
        )
        .await;
    assert_eq!(got, PacketId::DeviceResult);
    let r = DeviceResult::decode(b.as_slice()).unwrap();
    assert!(r.request_id.is_empty());
    d_err(r, 1);
    w.ping(&state, &sid).await;
    drop(state);
    tokio::fs::remove_file(path).await.unwrap();
}
