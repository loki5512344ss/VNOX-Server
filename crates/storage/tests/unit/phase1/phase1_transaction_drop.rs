use super::super::prekeys;
use super::*;
use crate::domain::storage::Pool;
use crate::domain::storage::phase1::*;

#[path = "../../phase1_support/identity/state.rs"]
mod state;

fn pool(s: &Storage) -> &sqlx::SqlitePool {
    let Pool::Sqlite(p) = &s.pool else {
        panic!("sqlite fixture")
    };
    p
}

fn claim_request(b: &Phase1Actor) -> DeviceRequest {
    DeviceRequest {
        request_id: uuid::Uuid::new_v4().to_string(),
        body: Some(device_request::Body::ClaimPrekey(DeviceClaimPrekey {
            account_id: b.account_id.clone(),
            device_id: b.device_id.clone(),
        })),
    }
}

// This exercises the actual private mutation helpers and owned native transaction,
// not cancellation of a full public Storage call, process death, or commit itself.
#[tokio::test]
async fn precommit_future_drop_rolls_back_private_send_and_claim_transactions() {
    for is_claim in [false, true] {
        let path = format!(
            "{}/phase1-drop-{}.sqlite",
            std::env::temp_dir().display(),
            uuid::Uuid::new_v4()
        );
        let s = Storage::connect_sqlite(&path).await.unwrap();
        let a = Phase1Actor {
            account_id: uuid::Uuid::new_v4().to_string(),
            device_id: format!("{:064x}", 1),
        };
        let b = Phase1Actor {
            account_id: uuid::Uuid::new_v4().to_string(),
            device_id: format!("{:064x}", 2),
        };
        for actor in [&a, &b] {
            s.phase1_device(
                actor,
                &DeviceRequest {
                    request_id: uuid::Uuid::new_v4().to_string(),
                    body: Some(device_request::Body::Register(DeviceRegister {
                        bundle: Some(DeviceBundle {
                            identity_ed25519: vec![1; 32],
                            identity_curve25519: vec![2; 32],
                        }),
                    })),
                },
            )
            .await
            .unwrap();
        }
        s.phase1_device(
            &b,
            &DeviceRequest {
                request_id: uuid::Uuid::new_v4().to_string(),
                body: Some(device_request::Body::PublishPrekeys(DevicePublishPrekeys {
                    prekeys: (1..=3)
                        .map(|n| PublicPrekey {
                            key_id: n.to_string(),
                            key: vec![n; 32],
                        })
                        .collect(),
                })),
            },
        )
        .await
        .unwrap();
        let expired = claim_request(&b);
        s.phase1_device(&a, &expired).await.unwrap();
        sqlx::query("UPDATE lnex_receipts SET created_at=0,charged_hour=0")
            .execute(pool(&s))
            .await
            .unwrap();
        sqlx::query("UPDATE lnex_accounts SET budget_clock_ms=2000000100000,mutation_window=3333333,claim_count=0,send_count=0").execute(pool(&s)).await.unwrap();
        let before = state::snapshot(pool(&s)).await;
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let (_resume_tx, resume_rx) = tokio::sync::oneshot::channel::<()>();
        let mut operation = Box::pin(async {
            let mut t = Tx::begin(&s).await.unwrap();
            t.locks(&[&a.account_id, &b.account_id]).await.unwrap();
            let sender = t.actor(&a).await.unwrap();
            let id = uuid::Uuid::new_v4().to_string();
            if is_claim {
                prekeys::claim(
                    &mut t,
                    &a,
                    &id,
                    &DeviceClaimPrekey {
                        account_id: b.account_id.clone(),
                        device_id: b.device_id.clone(),
                    },
                    true,
                )
                .await
                .unwrap();
            } else {
                send(
                    &mut t,
                    &a,
                    &sender,
                    &id,
                    &ToDeviceSend {
                        recipient_account_id: b.account_id.clone(),
                        recipient_device_id: b.device_id.clone(),
                        algorithm: "ln.encryption.olm.v1".into(),
                        message_type: 1,
                        ciphertext: vec![7],
                    },
                    true,
                )
                .await
                .unwrap();
            }
            // Prove arrival AFTER cleanup, budget charge, receipt insertion, and key/queue mutation.
            assert_eq!(
                t.count(
                    "SELECT COUNT(*) AS n FROM lnex_receipts WHERE request_id=$1",
                    args![&expired.request_id]
                )
                .await
                .unwrap(),
                0
            );
            assert_eq!(
                t.count(
                    "SELECT COUNT(*) AS n FROM lnex_receipts WHERE request_id=$1",
                    args![&id]
                )
                .await
                .unwrap(),
                1
            );
            assert_eq!(
                t.count("SELECT COUNT(*) AS n FROM lnex_prekeys", args![])
                    .await
                    .unwrap(),
                if is_claim { 1 } else { 2 }
            );
            assert_eq!(
                t.count("SELECT COUNT(*) AS n FROM lnex_to_device", args![])
                    .await
                    .unwrap(),
                if is_claim { 0 } else { 1 }
            );
            let budget = t
                .rows(
                    "SELECT claim_count,send_count FROM lnex_accounts WHERE account_id=$1",
                    args![&a.account_id],
                )
                .await
                .unwrap();
            assert_eq!(
                budget[0].number("claim_count").unwrap(),
                i64::from(is_claim)
            );
            assert_eq!(
                budget[0].number("send_count").unwrap(),
                i64::from(!is_claim)
            );
            let device = t
                .rows(
                    "SELECT next_ordinal FROM lnex_devices WHERE device_id=$1",
                    args![&b.device_id],
                )
                .await
                .unwrap();
            assert_eq!(
                device[0].number("next_ordinal").unwrap(),
                if is_claim { 1 } else { 2 }
            );
            ready_tx.send(()).unwrap();
            resume_rx.await.unwrap();
            t.commit().await.unwrap();
        });
        tokio::select! {
            () = &mut operation => panic!("transaction must wait before commit"),
            ready = ready_rx => ready.unwrap(),
        }
        // No timer/race: the owned transaction is suspended at the explicit precommit boundary.
        drop(operation);
        assert_eq!(state::snapshot(pool(&s)).await, before);
        pool(&s).close().await;
        let reopened = Storage::connect_sqlite(&path).await.unwrap();
        assert_eq!(state::snapshot(pool(&reopened)).await, before);
        pool(&reopened).close().await;
        tokio::fs::remove_file(path).await.unwrap();
    }
}
