use crate::{
    db,
    support::{Fixture, bundle, fixture, ping, send, stop},
};
use vnox_gateway::proto::v5::{self, Capability, client_frame::Body, server_frame::Body as Out};

const CAPS: [Capability; 1] = [Capability::DeviceDelivery];

async fn start() -> Fixture {
    fixture(CAPS.to_vec(), false).await
}

fn key() -> Vec<u8> {
    vec![3; 32]
}
#[tokio::test]
async fn register_device_pair_echoes_request_id() {
    let f = start().await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        101,
        Body::RegisterDevice(v5::RegisterDevice {
            bundle: Some(bundle()),
        }),
    )
    .await;
    let Some(Out::RegisterDeviceResult(r)) = frame.body else {
        panic!("expected RegisterDeviceResult");
    };
    let d = r.device.unwrap();
    assert_eq!(d.account_id, f.actor.account_id);
    assert_eq!(d.device_id, f.actor.device_id);
    assert_eq!(d.bundle, Some(bundle()));
    ping(&mut peer, 102).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn list_devices_pair_echoes_request_id() {
    let f = start().await;
    db::register(&f.state.storage, &f.actor).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        103,
        Body::ListDevices(v5::ListDevices {
            account_id: f.actor.account_id.clone(),
        }),
    )
    .await;
    let Some(Out::ListDevicesResult(r)) = frame.body else {
        panic!("expected ListDevicesResult");
    };
    assert_eq!(r.devices.len(), 1);
    assert_eq!(r.devices[0].device_id, f.actor.device_id);
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn publish_prekeys_pair_echoes_request_id() {
    let f = start().await;
    db::register(&f.state.storage, &f.actor).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        104,
        Body::PublishPrekeys(v5::PublishPrekeys {
            prekeys: vec![v5::PublicPrekey {
                key_id: "1".into(),
                key: key(),
            }],
        }),
    )
    .await;
    let Some(Out::PublishPrekeysResult(r)) = frame.body else {
        panic!("expected PublishPrekeysResult");
    };
    assert_eq!(r.available, 1);
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn claim_prekey_pair_echoes_request_id() {
    let f = start().await;
    let target = db::actor(&db::account(), 2);
    db::register(&f.state.storage, &f.actor).await;
    db::register(&f.state.storage, &target).await;
    db::publish(&f.state.storage, &target, 1, 1).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        105,
        Body::ClaimPrekey(v5::ClaimPrekey {
            account_id: target.account_id.clone(),
            device_id: target.device_id.clone(),
        }),
    )
    .await;
    let Some(Out::ClaimPrekeyResult(r)) = frame.body else {
        panic!("expected ClaimPrekeyResult");
    };
    assert_eq!(r.device.unwrap().device_id, target.device_id);
    let prekey = r.prekey.unwrap();
    assert_eq!(prekey.key_id, "1");
    let mut expected = vec![0; 32];
    expected[..8].copy_from_slice(&1i64.to_le_bytes());
    assert_eq!(prekey.key, expected);
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn count_prekeys_pair_echoes_request_id() {
    let f = start().await;
    db::register(&f.state.storage, &f.actor).await;
    db::publish(&f.state.storage, &f.actor, 1, 2).await;
    let (task, mut peer) = f.connect();
    let frame = send(&mut peer, 106, Body::CountPrekeys(v5::CountPrekeys {})).await;
    let Some(Out::CountPrekeysResult(r)) = frame.body else {
        panic!("expected CountPrekeysResult");
    };
    assert_eq!(r.available, 2);
    stop(task, peer).await;
    f.cleanup().await;
}
