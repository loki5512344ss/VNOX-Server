#![allow(dead_code, reason = "test fixtures use assertions and shared helpers")]
pub use vnox_gateway::domain::storage::phase1::*;
use vnox_gateway::domain::storage::{Pool, Storage};
pub async fn database() -> (Storage, String) {
    let path = format!(
        "{}/phase1-{}.sqlite",
        std::env::temp_dir().display(),
        uuid::Uuid::new_v4()
    );
    (Storage::connect_sqlite(&path).await.unwrap(), path)
}
pub fn actor(account: &str, n: u32) -> Phase1Actor {
    Phase1Actor {
        account_id: account.into(),
        device_id: format!("{n:064x}"),
    }
}
pub fn account() -> String {
    uuid::Uuid::new_v4().to_string()
}
/// Canonical UUID carrying a nonzero 64-bit frame id in its low bits.
pub fn rid() -> String {
    let mut id = 0u64;
    while id == 0 {
        id = rand::random();
    }
    frame_id(id)
}
pub fn frame_id(id: u64) -> String {
    uuid::Uuid::from_u128(u128::from(id)).to_string()
}
pub fn device(body: device_request::Body) -> DeviceRequest {
    DeviceRequest {
        request_id: rid(),
        body: Some(body),
    }
}
pub async fn register(s: &Storage, a: &Phase1Actor) {
    s.phase1_device(
        a,
        &device(device_request::Body::Register(DeviceRegister {
            bundle: Some(DeviceBundle {
                identity_ed25519: vec![1; 32],
                identity_curve25519: vec![2; 32],
            }),
        })),
    )
    .await
    .unwrap();
}
pub async fn publish(s: &Storage, a: &Phase1Actor, first: i64, count: i64) {
    s.phase1_device(
        a,
        &device(device_request::Body::PublishPrekeys(DevicePublishPrekeys {
            prekeys: (first..first + count)
                .map(|n| PublicPrekey {
                    key_id: n.to_string(),
                    key: {
                        let mut b = vec![0; 32];
                        b[..8].copy_from_slice(&n.to_le_bytes());
                        b
                    },
                })
                .collect(),
        })),
    )
    .await
    .unwrap();
}
pub fn claim(target: &Phase1Actor) -> DeviceRequest {
    device(device_request::Body::ClaimPrekey(DeviceClaimPrekey {
        account_id: target.account_id.clone(),
        device_id: target.device_id.clone(),
    }))
}
pub fn send(target: &Phase1Actor, size: usize) -> ToDeviceRequest {
    ToDeviceRequest {
        request_id: rid(),
        body: Some(to_device_request::Body::Send(ToDeviceSend {
            recipient_account_id: target.account_id.clone(),
            recipient_device_id: target.device_id.clone(),
            algorithm: "ln.encryption.olm.v1".into(),
            message_type: 1,
            ciphertext: vec![7; size],
        })),
    }
}
pub async fn pull(s: &Storage, a: &Phase1Actor) -> ToDevicePullReply {
    match s
        .phase1_to_device(
            a,
            &ToDeviceRequest {
                request_id: rid(),
                body: Some(to_device_request::Body::Pull(ToDevicePull { limit: 16 })),
            },
        )
        .await
        .unwrap()
        .body
        .unwrap()
    {
        to_device_reply::Body::Pull(p) => p,
        _ => panic!("not pull"),
    }
}
pub async fn ack(s: &Storage, a: &Phase1Actor, id: &str) -> u32 {
    match s
        .phase1_to_device(
            a,
            &ToDeviceRequest {
                request_id: rid(),
                body: Some(to_device_request::Body::Ack(ToDeviceAck {
                    delivery_ids: vec![id.into()],
                })),
            },
        )
        .await
        .unwrap()
        .body
        .unwrap()
    {
        to_device_reply::Body::Ack(p) => p.removed,
        _ => panic!("not ack"),
    }
}
pub async fn sql(s: &Storage, q: &str) {
    match &s.pool {
        Pool::Sqlite(p) => {
            sqlx::query(sqlx::AssertSqlSafe(q))
                .execute(p)
                .await
                .unwrap();
        }
        _ => panic!("sqlite fixture"),
    }
}
pub async fn scalar(s: &Storage, q: &str) -> i64 {
    match &s.pool {
        Pool::Sqlite(p) => sqlx::query_scalar(sqlx::AssertSqlSafe(q))
            .fetch_one(p)
            .await
            .unwrap(),
        _ => panic!("sqlite fixture"),
    }
}
pub async fn close(s: Storage) {
    match s.pool {
        Pool::Sqlite(p) => p.close().await,
        Pool::Postgres(p) => p.close().await,
    }
}
pub async fn cleanup(s: Storage, path: String) {
    close(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}
pub fn blob(key: &str, size: usize) -> OpaqueBlobRequest {
    OpaqueBlobRequest {
        request_id: rid(),
        body: Some(opaque_blob_request::Body::Put(OpaqueBlobPut {
            key: key.into(),
            ciphertext: vec![9; size],
        })),
    }
}
