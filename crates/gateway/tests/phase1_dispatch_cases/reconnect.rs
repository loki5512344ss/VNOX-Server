use super::*;
use vnox_gateway::domain::{session, storage::Storage};

#[tokio::test]
async fn reconnected_device_pulls_and_acknowledges_old_queue() {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let a = db::actor(&db::account(), 110);
    let b = db::actor(&db::account(), 111);
    let sibling = db::actor(&b.account_id, 112);
    for actor in [&a, &b, &sibling] {
        db::register(&s.storage, actor).await;
    }
    let sid = admit(&s, &a).await;
    let old = admit(&s, &b).await;
    let mut sender = Wire::new();
    let mut recipient = Wire::new();
    sender.features(&s, &sid, true).await;
    recipient.features(&s, &old, true).await;
    for _ in 0..16 {
        q_ok(sender.queue(&s, &sid, &db::send(&b, 16384), true).await);
    }
    b_ok(
        recipient
            .blob(&s, &old, &db::blob("reopen", 123), true)
            .await,
    );
    session::remove(&s.sessions, &old).await;
    s.rate_limiter.remove(&old);
    let fresh = admit(&s, &b).await;
    assert_ne!(old, fresh);
    let mut recipient = Wire::new();
    q_err(recipient.queue(&s, &fresh, &pull(), true).await, 2);
    recipient.features(&s, &fresh, true).await;
    let to_device_reply::Body::Pull(p) = q_ok(recipient.queue(&s, &fresh, &pull(), true).await)
    else {
        panic!()
    };
    assert_eq!(p.messages.len(), 16);
    assert!(!p.has_more);
    for (i, m) in p.messages.iter().enumerate() {
        assert_eq!(m.ordinal, (i + 1).to_string());
        assert_eq!(m.ciphertext.len(), 16384);
    }
    let other = admit(&s, &sibling).await;
    let mut other_wire = Wire::new();
    other_wire.features(&s, &other, true).await;
    let to_device_reply::Body::Pull(empty) =
        q_ok(other_wire.queue(&s, &other, &pull(), true).await)
    else {
        panic!()
    };
    assert!(empty.messages.is_empty());
    let to_device_reply::Body::Ack(r) = q_ok(
        other_wire
            .queue(
                &s,
                &other,
                &ack(p.messages.iter().map(|m| m.delivery_id.clone()).collect()),
                true,
            )
            .await,
    ) else {
        panic!()
    };
    assert_eq!(r.removed, 0);
    b_err(other_wire.blob(&s, &other, &get("reopen"), true).await, 6);
    let to_device_reply::Body::Ack(r) = q_ok(
        recipient
            .queue(
                &s,
                &fresh,
                &ack(p.messages.iter().map(|m| m.delivery_id.clone()).collect()),
                true,
            )
            .await,
    ) else {
        panic!()
    };
    assert_eq!(r.removed, 16);
    let to_device_reply::Body::Pull(r) = q_ok(recipient.queue(&s, &fresh, &pull(), true).await)
    else {
        panic!()
    };
    assert!(r.messages.is_empty());
    close_state(s).await;
    let s = state(Storage::connect_sqlite(&path).await.unwrap()).await;
    let sid = admit(&s, &b).await;
    let mut w = Wire::new();
    w.features(&s, &sid, true).await;
    let opaque_blob_reply::Body::Get(r) = b_ok(w.blob(&s, &sid, &get("reopen"), true).await) else {
        panic!()
    };
    assert_eq!(r.ciphertext.len(), 123);
    assert!(db::pull(&s.storage, &b).await.messages.is_empty());
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn lost_response_retries_same_send_and_claim() {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let a = db::actor(&db::account(), 120);
    let b = db::actor(&db::account(), 121);
    db::register(&s.storage, &a).await;
    db::register(&s.storage, &b).await;
    db::publish(&s.storage, &b, 1, 3).await;
    let sid = admit(&s, &a).await;
    let mut w = Wire::new();
    w.features(&s, &sid, true).await;
    let send = db::send(&b, 100);
    let claim = db::claim(&b);
    // Commit both through real dispatch, then discard the connection without
    // reading either response. Persisted receipts provide the independent oracle.
    let send_frame = client_frame(frame_request_id(&send.request_id), queue_body(&send));
    let claim_frame = client_frame(frame_request_id(&claim.request_id), device_body(&claim));
    let _ = w.call_v5(&s, &sid, send_frame).await;
    let _ = w.call_v5(&s, &sid, claim_frame).await;
    drop(w);
    let vnox_gateway::domain::storage::Pool::Sqlite(pool) = &s.storage.pool else {
        panic!()
    };
    let sent_bytes: Vec<u8> =
        sqlx::query_scalar("SELECT result FROM lnex_receipts WHERE request_id=$1")
            .bind(&send.request_id)
            .fetch_one(pool)
            .await
            .unwrap();
    let claimed_bytes: Vec<u8> =
        sqlx::query_scalar("SELECT result FROM lnex_receipts WHERE request_id=$1")
            .bind(&claim.request_id)
            .fetch_one(pool)
            .await
            .unwrap();
    let sent = ToDeviceResult {
        request_id: send.request_id.clone(),
        outcome: Some(to_device_result::Outcome::Result(
            ToDeviceReply::decode(sent_bytes.as_slice()).unwrap(),
        )),
    };
    let claimed = DeviceResult {
        request_id: claim.request_id.clone(),
        outcome: Some(device_result::Outcome::Result(
            DeviceReply::decode(claimed_bytes.as_slice()).unwrap(),
        )),
    };
    let to_device_reply::Body::Send(sent_body) = q_ok(sent.clone()) else {
        panic!()
    };
    q_ok(sent.clone());
    d_ok(claimed.clone());
    session::remove(&s.sessions, &sid).await;
    close_state(s).await; // ALL pools are explicitly closed, not just a cloned Storage.
    let s = state(Storage::connect_sqlite(&path).await.unwrap()).await;
    let fresh = admit(&s, &a).await;
    let mut w = Wire::new();
    w.features(&s, &fresh, true).await;
    assert_eq!(w.queue(&s, &fresh, &send, true).await, sent);
    assert_eq!(w.device(&s, &fresh, &claim, true).await, claimed);
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_prekeys").await,
        2
    );
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_to_device").await,
        1
    );
    // Replay after acknowledgement must not resurrect delivery.
    let recipient = admit(&s, &b).await;
    let mut rw = Wire::new();
    rw.features(&s, &recipient, true).await;
    q_ok(
        rw.queue(&s, &recipient, &ack(vec![sent_body.delivery_id]), true)
            .await,
    );
    assert_eq!(w.queue(&s, &fresh, &send, true).await, sent);
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_to_device").await,
        0
    );
    let mut changed = send;
    let Some(to_device_request::Body::Send(body)) = &mut changed.body else {
        panic!()
    };
    body.ciphertext.push(1);
    q_err(w.queue(&s, &fresh, &changed, true).await, 7);
    let changed = DeviceRequest {
        request_id: claim.request_id,
        body: Some(device_request::Body::ClaimPrekey(DeviceClaimPrekey {
            account_id: a.account_id.clone(),
            device_id: a.device_id.clone(),
        })),
    };
    d_err(w.device(&s, &fresh, &changed, true).await, 7);
    w.ping(&s, &fresh).await;
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn byte_guard_checks_full_encoded_pull_without_truncation_or_mutation() {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let a = db::actor(&db::account(), 130);
    db::register(&s.storage, &a).await;
    let sid = admit(&s, &a).await;
    let mut w = Wire::new();
    w.features(&s, &sid, true).await;
    for _ in 0..3 {
        q_ok(w.queue(&s, &sid, &db::send(&a, 16384), true).await);
    }
    let to_device_reply::Body::Pull(r) = q_ok(w.queue(&s, &sid, &pull(), true).await) else {
        panic!()
    };
    assert_eq!(r.messages.len(), 3);
    // Corrupt fixture rows bypass ingress only to exercise the mandatory encoded
    // response guard at its actual branch, rather than assuming current item caps.
    // First+second ciphertext alone totals exactly 1 MiB; metadata tips it over.
    db::sql(
        &s.storage,
        "UPDATE lnex_to_device SET ciphertext=zeroblob(1032192) WHERE ordinal=2",
    )
    .await;
    let to_device_reply::Body::Pull(r) = q_ok(w.queue(&s, &sid, &pull(), true).await) else {
        panic!()
    };
    assert_eq!(r.messages.len(), 1);
    assert!(r.has_more);
    db::sql(
        &s.storage,
        "UPDATE lnex_to_device SET ciphertext=zeroblob(1048576)",
    )
    .await;
    q_err(w.queue(&s, &sid, &pull(), true).await, 11);
    assert_eq!(
        db::scalar(&s.storage, "SELECT COUNT(*) FROM lnex_to_device").await,
        3
    );
    w.ping(&s, &sid).await;
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}
