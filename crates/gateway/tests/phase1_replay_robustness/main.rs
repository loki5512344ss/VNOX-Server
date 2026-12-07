#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test fixtures use assertions and shared helpers"
)]
#[path = "../phase1_support/mod.rs"]
mod phase1_support;

#[path = "../phase1_support/identity/state.rs"]
mod state;
use phase1_support::*;
use prost::Message;
use vnox_gateway::{
    domain::storage::{Pool, Storage},
    proto::*,
};

fn pool(s: &Storage) -> &sqlx::SqlitePool {
    let Pool::Sqlite(p) = &s.pool else {
        panic!("sqlite fixture")
    };
    p
}

async fn replace_result(s: &Storage, id: &str, bytes: &[u8]) {
    assert_eq!(
        sqlx::query("UPDATE lnex_receipts SET result=$1 WHERE request_id=$2")
            .bind(bytes)
            .bind(id)
            .execute(pool(s))
            .await
            .unwrap()
            .rows_affected(),
        1
    );
}

#[tokio::test]
async fn stored_send_replay_rejects_invalid_success_without_mutation() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    let request = send(&b, 1);
    let original = s.phase1_to_device(&a, &request).await.unwrap();
    let Some(to_device_reply::Body::Send(valid)) = original.body.clone() else {
        panic!("send reply")
    };
    let mut cases = vec![
        ("malformed protobuf", vec![255]),
        ("absent body", ToDeviceReply::default().encode_to_vec()),
        (
            "wrong variant",
            ToDeviceReply {
                body: Some(to_device_reply::Body::Ack(ToDeviceAckReply { removed: 0 })),
            }
            .encode_to_vec(),
        ),
    ];
    for (name, delivery_id, ordinal) in [
        ("default send", "", ""),
        ("invalid delivery", "not-a-uuid", "1"),
        (
            "noncanonical delivery",
            "AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA",
            "1",
        ),
        ("zero ordinal", valid.delivery_id.as_str(), "0"),
        ("negative ordinal", valid.delivery_id.as_str(), "-1"),
        ("noncanonical ordinal", valid.delivery_id.as_str(), "01"),
        (
            "overflow ordinal",
            valid.delivery_id.as_str(),
            "9223372036854775808",
        ),
    ] {
        cases.push((
            name,
            ToDeviceReply {
                body: Some(to_device_reply::Body::Send(ToDeviceSendReply {
                    delivery_id: delivery_id.into(),
                    ordinal: ordinal.into(),
                })),
            }
            .encode_to_vec(),
        ));
    }
    let mut accepted = Vec::new();
    for (name, bytes) in cases {
        replace_result(&s, &request.request_id, &bytes).await;
        let before = state::snapshot(pool(&s)).await;
        match s.phase1_to_device(&a, &request).await {
            Err(e) => {
                assert_eq!(e.code, 11, "{name}");
                assert_eq!(e.message, "storage failure");
            }
            Ok(_) => accepted.push(name),
        }
        assert_eq!(state::snapshot(pool(&s)).await, before, "{name}");
    }
    replace_result(&s, &request.request_id, &original.encode_to_vec()).await;
    assert_eq!(s.phase1_to_device(&a, &request).await.unwrap(), original);
    cleanup(s, path).await;
    assert!(
        accepted.is_empty(),
        "invalid stored send successes accepted: {accepted:?}"
    );
}

#[tokio::test]
async fn stored_claim_replay_rejects_invalid_success_without_mutation() {
    let (s, path) = database().await;
    let a = actor(&account(), 1);
    let b = actor(&account(), 2);
    register(&s, &a).await;
    register(&s, &b).await;
    publish(&s, &b, 1, 3).await;
    let request = claim(&b);
    let original = s.phase1_device(&a, &request).await.unwrap();
    let Some(device_reply::Body::ClaimPrekey(valid)) = original.body.clone() else {
        panic!("claim reply")
    };
    let mut cases = vec![
        ("malformed protobuf", vec![255]),
        ("absent body", DeviceReply::default().encode_to_vec()),
        (
            "wrong variant",
            DeviceReply {
                body: Some(device_reply::Body::PrekeyCount(DevicePrekeyCountReply {
                    available: 101,
                })),
            }
            .encode_to_vec(),
        ),
    ];
    let mut add = |name, reply| {
        cases.push((
            name,
            DeviceReply {
                body: Some(device_reply::Body::ClaimPrekey(reply)),
            }
            .encode_to_vec(),
        ))
    };
    add("default claim", DeviceClaimPrekeyReply::default());
    add(
        "missing device",
        DeviceClaimPrekeyReply {
            device: None,
            ..valid.clone()
        },
    );
    add(
        "missing prekey",
        DeviceClaimPrekeyReply {
            prekey: None,
            ..valid.clone()
        },
    );
    let mut bad = valid.clone();
    bad.device.as_mut().unwrap().bundle = None;
    add("missing bundle", bad);
    for value in ["", "bad", "AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA"] {
        let mut bad = valid.clone();
        bad.device.as_mut().unwrap().account_id = value.into();
        add("invalid account", bad);
    }
    for value in ["", "xyz", &"A".repeat(64)] {
        let mut bad = valid.clone();
        bad.device.as_mut().unwrap().device_id = value.into();
        add("invalid device", bad);
    }
    let mut bad = valid.clone();
    bad.device.as_mut().unwrap().account_id = account();
    add("different target account", bad);
    let mut bad = valid.clone();
    bad.device.as_mut().unwrap().device_id = format!("{:064x}", 99);
    add("different target device", bad);
    for value in ["", "0", "-1", "+1", "01", "9223372036854775808"] {
        let mut bad = valid.clone();
        bad.prekey.as_mut().unwrap().key_id = value.into();
        add("invalid key id", bad);
    }
    for len in [0, 31, 33] {
        let mut bad = valid.clone();
        bad.prekey.as_mut().unwrap().key = vec![1; len];
        add("invalid prekey length", bad);
        for curve in [false, true] {
            let mut bad = valid.clone();
            let bundle = bad.device.as_mut().unwrap().bundle.as_mut().unwrap();
            if curve {
                bundle.identity_curve25519 = vec![1; len];
            } else {
                bundle.identity_ed25519 = vec![1; len];
            }
            add("invalid identity length", bad);
        }
    }
    let mut accepted = Vec::new();
    for (name, bytes) in cases {
        replace_result(&s, &request.request_id, &bytes).await;
        let before = state::snapshot(pool(&s)).await;
        match s.phase1_device(&a, &request).await {
            Err(e) => {
                assert_eq!(e.code, 11, "{name}");
                assert_eq!(e.message, "storage failure");
            }
            Ok(_) => accepted.push(name),
        }
        assert_eq!(state::snapshot(pool(&s)).await, before, "{name}");
    }
    replace_result(&s, &request.request_id, &original.encode_to_vec()).await;
    assert_eq!(s.phase1_device(&a, &request).await.unwrap(), original);
    cleanup(s, path).await;
    assert!(
        accepted.is_empty(),
        "invalid stored claim successes accepted: {accepted:?}"
    );
}

#[tokio::test]
async fn eligible_receipt_cleanup_then_late_insert_abort_rolls_back_on_reopen() {
    for is_claim in [false, true] {
        let (s, path) = database().await;
        let a = actor(&account(), 1);
        let b = actor(&account(), 2);
        register(&s, &a).await;
        register(&s, &b).await;
        publish(&s, &b, 1, 3).await;
        let expired = claim(&b);
        s.phase1_device(&a, &expired).await.unwrap();
        sql(&s, "UPDATE lnex_receipts SET created_at=0,charged_hour=0").await;
        sql(&s, "UPDATE lnex_accounts SET budget_clock_ms=2000000100000,mutation_window=3333333,claim_count=0,send_count=0").await;
        // This abort is reachable only if cleanup actually removed the eligible receipt.
        // If cleanup is skipped, insertion succeeds and the error assertion fails.
        sql(
            &s,
            &format!(
                "CREATE TRIGGER phase1_cleanup_abort BEFORE INSERT ON lnex_receipts \
             WHEN NOT EXISTS (SELECT 1 FROM lnex_receipts WHERE request_id='{}') \
             BEGIN SELECT RAISE(ABORT,'test late insert after cleanup'); END",
                expired.request_id
            ),
        )
        .await;
        let before = state::snapshot(pool(&s)).await;
        let claim_request = claim(&b);
        let send_request = send(&b, 1);
        let e = if is_claim {
            s.phase1_device(&a, &claim_request).await.unwrap_err()
        } else {
            s.phase1_to_device(&a, &send_request).await.unwrap_err()
        };
        assert_eq!(e.code, 11);
        assert_eq!(e.message, "storage failure");
        assert_eq!(state::snapshot(pool(&s)).await, before);
        close(s).await;
        let s = Storage::connect_sqlite(&path).await.unwrap();
        assert_eq!(state::snapshot(pool(&s)).await, before);
        sql(&s, "DROP TRIGGER phase1_cleanup_abort").await;
        // Same operation can succeed once only the injected late failure is removed.
        if is_claim {
            s.phase1_device(&a, &claim_request).await.unwrap();
        } else {
            s.phase1_to_device(&a, &send_request).await.unwrap();
        }
        assert_eq!(
            scalar(
                &s,
                &format!(
                    "SELECT COUNT(*) FROM lnex_receipts WHERE request_id='{}'",
                    expired.request_id
                )
            )
            .await,
            0
        );
        assert_ne!(state::snapshot(pool(&s)).await, before);
        cleanup(s, path).await;
    }
}
