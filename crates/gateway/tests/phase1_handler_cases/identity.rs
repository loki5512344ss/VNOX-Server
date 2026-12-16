use super::*;

#[tokio::test]
async fn handler_uses_admitted_identity_not_payload() {
    let (storage, path) = db::database().await;
    let state = state(storage).await;
    let owner = db::account();
    let a = db::actor(&owner, 20);
    let sibling = db::actor(&owner, 21);
    let victim = db::actor(&db::account(), 22);
    let imposter = db::actor(&db::account(), 20);
    let mut w = Wire::new();
    let mut sessions = Vec::new();
    for actor in [&a, &sibling, &victim, &imposter] {
        let sid = admit(&state, actor).await;
        w.features(&state, &sid, true).await;
        sessions.push(sid);
    }
    for sid in &sessions[..3] {
        d_ok(w.device(&state, sid, &registration(), false).await);
    }
    d_err(
        w.device(&state, &sessions[3], &registration(), false).await,
        5,
    );
    d_err(
        w.device(
            &state,
            &sessions[3],
            &db::device(device_request::Body::PrekeyCount(DevicePrekeyCount {})),
            false,
        )
        .await,
        5,
    );
    // Pretend owner/sender fields are unknown protobuf tags. They are ignored, not authority.
    let mut unknown = vec![0xa2, 6, 36];
    unknown.extend(victim.account_id.as_bytes());
    unknown.extend([0xaa, 6, 64]);
    unknown.extend(victim.device_id.as_bytes());
    let send = db::send(&victim, 20);
    let v5::client_frame::Body::SendToDevice(msg) = queue_body(&send) else {
        panic!("send body")
    };
    let frame = frame_with_extra(frame_request_id(&send.request_id), 21, &msg, &unknown);
    let response = w.call_v5(&state, &sessions[0], frame).await;
    assert!(matches!(
        response.body,
        Some(v5::server_frame::Body::SendToDeviceResult(_))
    ));
    let to_device_reply::Body::Pull(received) =
        q_ok(w.queue(&state, &sessions[2], &pull(), false).await)
    else {
        panic!()
    };
    assert_eq!(received.messages.len(), 1);
    let msg = &received.messages[0];
    assert_eq!(msg.sender_account_id, a.account_id);
    assert_eq!(msg.sender_device_id, a.device_id);
    assert_eq!(msg.sender_key, vec![2; 32]);
    let to_device_reply::Body::Ack(reply) = q_ok(
        w.queue(
            &state,
            &sessions[1],
            &ack(vec![msg.delivery_id.clone()]),
            false,
        )
        .await,
    ) else {
        panic!()
    };
    assert_eq!(reply.removed, 0);
    assert_eq!(db::pull(&state.storage, &victim).await.messages.len(), 1);
    // Also queue to the sibling account device: same-account isolation, not only cross-account.
    q_ok(w.queue(&state, &sessions[2], &db::send(&a, 1), false).await);
    let own_msg = db::pull(&state.storage, &a).await.messages[0]
        .delivery_id
        .clone();
    let to_device_reply::Body::Ack(reply) = q_ok(
        w.queue(&state, &sessions[1], &ack(vec![own_msg]), false)
            .await,
    ) else {
        panic!()
    };
    assert_eq!(reply.removed, 0);
    let to_device_reply::Body::Pull(reply) =
        q_ok(w.queue(&state, &sessions[1], &pull(), false).await)
    else {
        panic!()
    };
    assert!(reply.messages.is_empty());
    let put = db::blob("private", 10);
    let v5::client_frame::Body::PutBlob(msg) = blob_body(&put) else {
        panic!("put body")
    };
    let frame = frame_with_extra(frame_request_id(&put.request_id), 24, &msg, &unknown);
    let response = w.call_v5(&state, &sessions[0], frame).await;
    assert!(matches!(
        response.body,
        Some(v5::server_frame::Body::PutBlobResult(_))
    ));
    b_err(
        w.blob(&state, &sessions[1], &get("private"), false).await,
        6,
    );
    let opaque_blob_reply::Body::Delete(reply) = b_ok(
        w.blob(&state, &sessions[1], &delete("private"), false)
            .await,
    ) else {
        panic!()
    };
    assert!(!reply.removed);
    b_ok(
        w.blob(&state, &sessions[1], &db::blob("private", 3), false)
            .await,
    );
    let opaque_blob_reply::Body::Get(reply) =
        b_ok(w.blob(&state, &sessions[0], &get("private"), false).await)
    else {
        panic!()
    };
    assert_eq!(reply.ciphertext, vec![9; 10]);
    // Invalid admitted UUID/key does not fall back to nickname, token or payload.
    state
        .sessions
        .write()
        .await
        .get_mut(&sessions[0])
        .unwrap()
        .account_id = String::new();
    d_err(
        w.device(&state, &sessions[0], &registration(), false).await,
        3,
    );
    state
        .sessions
        .write()
        .await
        .get_mut(&sessions[0])
        .unwrap()
        .account_id = owner;
    state
        .sessions
        .write()
        .await
        .get_mut(&sessions[0])
        .unwrap()
        .user_id = "bad".into();
    d_err(
        w.device(&state, &sessions[0], &registration(), false).await,
        3,
    );
    w.ping(&state, &sessions[0]).await;
    drop(state);
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn all_device_and_blob_operations_return_matching_reply_and_business_errors() {
    let (storage, path) = db::database().await;
    let state = state(storage).await;
    let a = db::actor(&db::account(), 30);
    let sid = admit(&state, &a).await;
    let mut w = Wire::new();
    w.features(&state, &sid, true).await;
    d_ok(w.device(&state, &sid, &registration(), false).await);
    let mut changed = registration();
    let Some(device_request::Body::Register(r)) = &mut changed.body else {
        panic!()
    };
    r.bundle.as_mut().unwrap().identity_ed25519[0] = 8;
    d_err(w.device(&state, &sid, &changed, false).await, 7);
    let list = db::device(device_request::Body::List(DeviceList {
        account_id: a.account_id.clone(),
    }));
    let device_reply::Body::List(r) = d_ok(w.device(&state, &sid, &list, false).await) else {
        panic!()
    };
    assert_eq!(r.devices.len(), 1);
    let claim = db::claim(&a);
    d_err(w.device(&state, &sid, &claim, false).await, 8);
    let publish = db::device(device_request::Body::PublishPrekeys(DevicePublishPrekeys {
        prekeys: vec![PublicPrekey {
            key_id: "1".into(),
            key: vec![4; 32],
        }],
    }));
    assert!(matches!(
        d_ok(w.device(&state, &sid, &publish, false).await),
        device_reply::Body::PublishPrekeys(DevicePublishPrekeysReply { available: 1 })
    ));
    d_err(w.device(&state, &sid, &publish, false).await, 7);
    assert!(matches!(
        d_ok(w.device(&state, &sid, &claim, false).await),
        device_reply::Body::ClaimPrekey(_)
    ));
    assert!(matches!(
        d_ok(
            w.device(
                &state,
                &sid,
                &db::device(device_request::Body::PrekeyCount(DevicePrekeyCount {})),
                false
            )
            .await
        ),
        device_reply::Body::PrekeyCount(DevicePrekeyCountReply { available: 0 })
    ));
    d_err(
        w.device(
            &state,
            &sid,
            &db::claim(&db::actor(&db::account(), 99)),
            false,
        )
        .await,
        6,
    );
    b_ok(w.blob(&state, &sid, &db::blob("key", 65536), false).await);
    let opaque_blob_reply::Body::Get(r) = b_ok(w.blob(&state, &sid, &get("key"), false).await)
    else {
        panic!()
    };
    assert_eq!(r.ciphertext.len(), 65536);
    b_err(
        w.blob(&state, &sid, &db::blob("key", 65537), false).await,
        1,
    );
    assert!(matches!(
        b_ok(w.blob(&state, &sid, &delete("key"), false).await),
        opaque_blob_reply::Body::Delete(OpaqueBlobDeleteReply { removed: true, .. })
    ));
    b_err(w.blob(&state, &sid, &get("key"), false).await, 6);
    assert!(matches!(
        b_ok(w.blob(&state, &sid, &delete("key"), false).await),
        opaque_blob_reply::Body::Delete(OpaqueBlobDeleteReply { removed: false, .. })
    ));
    // Real DB failure is a bounded internal result, not SQL leakage or run_session failure.
    db::sql(&state.storage, "CREATE TRIGGER reject_phase1_blob BEFORE INSERT ON lnex_blobs BEGIN SELECT RAISE(ABORT, 'private database detail'); END").await;
    b_err(
        w.blob(&state, &sid, &db::blob("failure", 1), false).await,
        11,
    );
    w.ping(&state, &sid).await;
    drop(state);
    tokio::fs::remove_file(path).await.unwrap();
}
