use super::*;
use prost::Message;

#[allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test fixtures use assertions and shared helpers"
)]
async fn oversized_late_duplicate_uses_empty_correlation(pid: PacketId, cap: usize, last: &str) {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let a = db::actor(&db::account(), 61);
    let sid = admit(&s, &a).await;
    let mut w = Wire::new();
    w.features(&s, &sid, true).await;
    let first = "11111111-1111-4111-8111-111111111111";
    let (result_pid, mut bytes, devices) = match pid {
        PacketId::DeviceRequest => (
            PacketId::DeviceResult,
            DeviceRequest {
                request_id: first.into(),
                ..registration()
            }
            .encode_to_vec(),
            0,
        ),
        PacketId::ToDeviceRequest => {
            db::register(&s.storage, &a).await;
            (
                PacketId::ToDeviceResult,
                ToDeviceRequest {
                    request_id: first.into(),
                    ..db::send(&a, 1)
                }
                .encode_to_vec(),
                1,
            )
        }
        PacketId::OpaqueBlobRequest => {
            db::register(&s.storage, &a).await;
            (
                PacketId::OpaqueBlobResult,
                OpaqueBlobRequest {
                    request_id: first.into(),
                    ..db::blob("late-duplicate", 1)
                }
                .encode_to_vec(),
                1,
            )
        }
        _ => panic!("not a phase1 request"),
    };
    // The effective singular tag 1 is entirely AFTER the family's raw bound.
    while bytes.len() <= cap {
        bytes.extend([0xa0, 6, 0]);
    }
    assert!(bytes.len() > cap);
    bytes.extend([10, u8::try_from(last.len()).unwrap()]);
    bytes.extend(last.as_bytes());
    let effective = match pid {
        PacketId::DeviceRequest => DeviceRequest::decode(bytes.as_slice()).unwrap().request_id,
        PacketId::ToDeviceRequest => {
            ToDeviceRequest::decode(bytes.as_slice())
                .unwrap()
                .request_id
        }
        _ => {
            OpaqueBlobRequest::decode(bytes.as_slice())
                .unwrap()
                .request_id
        }
    };
    assert_eq!(effective, last);

    let mut correlations = Vec::new();
    for dispatch in [false, true] {
        let (got, response) = w.call(&s, &sid, pid, &bytes, dispatch).await;
        assert_eq!(got, result_pid);
        let correlation = match pid {
            PacketId::DeviceRequest => {
                let r = DeviceResult::decode(response.as_slice()).unwrap();
                let id = r.request_id.clone();
                d_err(r, 1);
                id
            }
            PacketId::ToDeviceRequest => {
                let r = ToDeviceResult::decode(response.as_slice()).unwrap();
                let id = r.request_id.clone();
                q_err(r, 1);
                id
            }
            _ => {
                let r = OpaqueBlobResult::decode(response.as_slice()).unwrap();
                let id = r.request_id.clone();
                b_err(r, 1);
                id
            }
        };
        correlations.push(correlation);
        w.ping(&s, &sid).await;
        assert_eq!(
            db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_devices").await,
            devices
        );
        for table in [
            "lnex_prekeys",
            "lnex_to_device",
            "lnex_receipts",
            "lnex_blobs",
        ] {
            assert_eq!(
                db::scalar(&s.storage, &format!("SELECT COUNT(*) FROM {table}")).await,
                0,
                "oversized request mutated {table}"
            );
        }
    }
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
    // Oversized correlation is deliberately unrecoverable, never a prefix's stale UUID.
    assert_eq!(correlations, vec![String::new(); 2]);
}

#[tokio::test]
async fn oversized_device_late_valid_duplicate_never_echoes_stale_uuid() {
    oversized_late_duplicate_uses_empty_correlation(
        PacketId::DeviceRequest,
        32 * 1024,
        "22222222-2222-4222-8222-222222222222",
    )
    .await;
}

#[tokio::test]
async fn oversized_device_late_invalid_duplicate_never_echoes_stale_uuid() {
    oversized_late_duplicate_uses_empty_correlation(PacketId::DeviceRequest, 32 * 1024, "bad")
        .await;
}

#[tokio::test]
async fn oversized_to_device_late_valid_duplicate_never_echoes_stale_uuid() {
    oversized_late_duplicate_uses_empty_correlation(
        PacketId::ToDeviceRequest,
        24 * 1024,
        "22222222-2222-4222-8222-222222222222",
    )
    .await;
}

#[tokio::test]
async fn oversized_to_device_late_invalid_duplicate_never_echoes_stale_uuid() {
    oversized_late_duplicate_uses_empty_correlation(PacketId::ToDeviceRequest, 24 * 1024, "bad")
        .await;
}

#[tokio::test]
async fn oversized_blob_late_valid_duplicate_never_echoes_stale_uuid() {
    oversized_late_duplicate_uses_empty_correlation(
        PacketId::OpaqueBlobRequest,
        68 * 1024,
        "22222222-2222-4222-8222-222222222222",
    )
    .await;
}

#[tokio::test]
async fn oversized_blob_late_invalid_duplicate_never_echoes_stale_uuid() {
    oversized_late_duplicate_uses_empty_correlation(PacketId::OpaqueBlobRequest, 68 * 1024, "bad")
        .await;
}

#[tokio::test]
async fn malformed_duplicate_correlation_never_echoes_a_stale_uuid() {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let a = db::actor(&db::account(), 60);
    let sid = admit(&s, &a).await;
    let mut w = Wire::new();
    w.features(&s, &sid, true).await;
    let first = db::account();
    let last = db::account();
    let mut prefix = vec![10, 36];
    prefix.extend(first.as_bytes());
    let mut repeated = prefix.clone();
    repeated.extend([10, 36]);
    repeated.extend(last.as_bytes());
    repeated.extend([18, 127]);
    let mut truncated = prefix.clone();
    truncated.extend([10, 36, b'x']);
    let mut wrong_wire = prefix.clone();
    wrong_wire.extend([8, 1]);
    let mut overflow = prefix.clone();
    overflow.extend([18, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255]);
    for (bytes, expected) in [
        (repeated, last),
        (truncated, String::new()),
        (wrong_wire, String::new()),
        (overflow, first),
    ] {
        let (pid, bytes) = w
            .call(&s, &sid, PacketId::DeviceRequest, &bytes, false)
            .await;
        assert_eq!(pid, PacketId::DeviceResult);
        let r = DeviceResult::decode(bytes.as_slice()).unwrap();
        assert_eq!(r.request_id, expected);
        d_err(r, 1);
        w.ping(&s, &sid).await;
    }
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_devices").await,
        0
    );
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}
