#[path = "../phase1_handler_support/mod.rs"]
mod phase1_handler_support;
use phase1_handler_support::*;
use vnox_gateway::proto::*;

#[path = "../phase1_handler_cases/budgets.rs"]
mod budgets;

#[path = "../phase1_handler_cases/correlation.rs"]
mod correlation;

#[path = "../phase1_handler_cases/identity.rs"]
mod identity;

#[path = "../phase1_handler_cases/validation.rs"]
mod validation;

#[tokio::test]
async fn real_handler_registers_and_gates_admitted_sessions() {
    let (storage, path) = db::database().await;
    let state = state(storage).await;
    let actor = db::actor(&db::account(), 1);
    let sid = admit(&state, &actor).await;
    let mut wire = Wire::new();
    let r = registration();
    d_err(wire.device(&state, "absent", &r, false).await, 3);
    d_err(wire.device(&state, &sid, &r, false).await, 2);
    q_err(wire.queue(&state, "absent", &pull(), false).await, 3);
    b_err(wire.blob(&state, "absent", &get("key"), false).await, 3);
    q_err(wire.queue(&state, &sid, &pull(), false).await, 2);
    b_err(wire.blob(&state, &sid, &get("key"), false).await, 2);
    assert_eq!(
        db::scalar(&state.storage, "SELECT COUNT(*) FROM lnex_devices").await,
        0
    );
    wire.features(&state, &sid, true).await;
    let count = db::device(device_request::Body::PrekeyCount(DevicePrekeyCount {}));
    d_err(wire.device(&state, &sid, &count, false).await, 4);
    q_err(wire.queue(&state, &sid, &pull(), false).await, 4);
    b_err(wire.blob(&state, &sid, &get("key"), false).await, 4);
    let device_reply::Body::Register(reply) = d_ok(wire.device(&state, &sid, &r, false).await)
    else {
        panic!()
    };
    let registered = reply.device.unwrap();
    assert_eq!(registered.account_id, actor.account_id);
    assert_eq!(registered.device_id, actor.device_id);
    d_ok(wire.device(&state, &sid, &count, false).await);
    wire.ping(&state, &sid).await;
    drop(state);
    tokio::fs::remove_file(path).await.unwrap();
}
