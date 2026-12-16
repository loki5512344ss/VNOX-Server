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
async fn all_request_families_are_nonfatal_and_write_expected_rows() {
    let (storage, path) = db::database().await;
    let state = state(storage).await;
    let a = db::actor(&db::account(), 100);
    let sid = admit(&state, &a).await;
    let mut w = Wire::new();
    w.features(&state, &sid, true).await;
    d_ok(w.device(&state, &sid, &registration(), true).await);
    q_ok(w.queue(&state, &sid, &db::send(&a, 16), true).await);
    b_ok(w.blob(&state, &sid, &db::blob("dispatch", 16), true).await);
    // Invalid requests stay correlated to the frame request id and nonfatal.
    let invalid = db::device(device_request::Body::List(DeviceList {
        account_id: "bad".into(),
    }));
    let result = w.device(&state, &sid, &invalid, true).await;
    assert_eq!(result.request_id, invalid.request_id);
    d_err(result, 1);
    w.ping(&state, &sid).await;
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
    drop(state);
    tokio::fs::remove_file(path).await.unwrap();
}
