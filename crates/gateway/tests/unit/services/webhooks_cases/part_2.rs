#[tokio::test]
async fn http_delivery_route_enforces_auth_and_streamed_body_limit() {
    let (state, hook, key) = fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, incoming::router(state))
            .await
            .unwrap()
    });
    #[allow(deprecated, reason = "test transport uses the configured ring backend")]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let target = format!("http://{address}/v1/webhooks/{}", hook.id);
    let response = client
        .post(&target)
        .json(&serde_json::json!({"content":"hello"}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = client
        .post(&target)
        .bearer_auth(&key)
        .json(&serde_json::json!({"content":"hello"}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let response = client
        .post(&target)
        .bearer_auth(&key)
        .body(vec![b'x'; MAX_BODY + 1])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    task.abort();
    let _ = task.await;
}

#[test]
fn rate_limit_and_content_boundaries() {
    let runtime = Runtime::default();
    for _ in 0..10 {
        assert!(runtime.consume("hook"))
    }
    assert!(!runtime.consume("hook"));
    assert!(runtime.consume("another"));
    assert!(valid_content(&"я".repeat(MAX_CONTENT)));
    assert!(!valid_content(&"я".repeat(MAX_CONTENT + 1)));
    assert!(!valid_content("@EVERYONE hi"));
    assert!(!valid_content("\0"));
    assert!(valid_content("line\nnext\ttab"));
}

#[tokio::test]
async fn lnex_management_rejects_stranger_and_creates_only_for_owner() {
    use crate::proto::v5::{self, CreateWebhook, WebhookDirection, WebhookProvider};
    let (s, _, _) = fixture().await;
    let req = CreateWebhook {
        channel_id: "target".into(),
        name: "builds".into(),
        direction: WebhookDirection::Incoming as i32,
        provider: WebhookProvider::Generic as i32,
        endpoint: String::new(),
    };
    for (user, allow) in [("stranger", false), ("owner", true)] {
        let session = session::create(&s.sessions, user.into(), user.into()).await;
        let (mut stream, mut peer) = tokio::io::duplex(65536);
        let mut seq = 0;
        let mut sink = crate::net::outbound::SessionSink::new(&mut stream, &mut seq);
        sink.set_request_id(17);
        let mut ctx = crate::handler::Ctx {
            outbound: &mut sink,
            state: &s,
        };
        management::handle(
            &mut ctx,
            &session.session_id,
            management::Request::Create(req.clone()),
        )
        .await
        .unwrap();
        let frame = crate::net::io::read_server_frame(&mut peer).await.unwrap();
        assert_eq!(frame.request_id, 17);
        if allow {
            assert!(matches!(frame.body, Some(v5::server_frame::Body::CreateWebhookResult(_))));
        } else {
            let Some(v5::server_frame::Body::Error(error)) = frame.body else { panic!("expected Error"); };
            assert_eq!(v5::codes::error_code_or_internal(error.code), v5::ErrorCode::Forbidden);
        }
    }
    let hooks = s.storage.hooks("target").await.unwrap();
    assert_eq!(hooks.len(), 2);
    assert!(hooks.iter().all(|h| h.creator_id == "owner"));
}

#[tokio::test]
async fn durable_outbox_and_receipts_survive_database_reopen() {
    let (_, mut hook, secret) = fixture().await;
    let path = std::env::temp_dir().join(format!("vnox-outbox-{}.sqlite", uuid::Uuid::new_v4()));
    let database = Storage::connect_sqlite(path.to_str().unwrap())
        .await
        .unwrap();
    database.insert_hook(&hook).await.unwrap();
    hook.id = "outgoing".into();
    hook.direction = "outgoing".into();
    hook.sealed_secret = secrets::seal(&[7; 32], &hook.id, &secret).unwrap();
    database.insert_hook(&hook).await.unwrap();
    let msg = ChatMessagePayload {
        message_id: "persistent".into(),
        channel_id: "target".into(),
        sender_id: "webhook:incoming".into(),
        content: "hello".into(),
        timestamp: now_ms(),
        edited: false,
        reply_to: None,
    };
    let hash = secrets::digest(b"body");
    let token_hash = secrets::digest(secret.as_bytes());
    database
        .save_webhook_message(&msg, Some(("incoming", "delivery1", &hash, &token_hash)))
        .await
        .unwrap();
    if let crate::domain::storage::Pool::Sqlite(p) = &database.pool {
        p.close().await;
    }
    drop(database);
    let reopened = Storage::connect_sqlite(path.to_str().unwrap())
        .await
        .unwrap();
    assert_eq!(reopened.due_webhooks().await.unwrap().len(), 1);
    assert_eq!(reopened.get_history("target", 10).await.unwrap().len(), 1);
    assert!(
        !reopened
            .save_webhook_message(&msg, Some(("incoming", "delivery1", &hash, &token_hash)))
            .await
            .unwrap()
    );
    if let crate::domain::storage::Pool::Sqlite(p) = &reopened.pool {
        p.close().await;
    }
    drop(reopened);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn management_lists_active_hooks_after_many_revocations() {
    let (state, mut hook, _) = fixture().await;
    state.storage.revoke_hook(&hook.id).await.unwrap();
    for index in 0..70 {
        hook.id = format!("retired-{index}");
        hook.created_at = index;
        state.storage.insert_hook(&hook).await.unwrap();
        state.storage.revoke_hook(&hook.id).await.unwrap();
    }
    hook.id = "current-integration".into();
    hook.created_at = 100;
    state.storage.insert_hook(&hook).await.unwrap();
    let listed = state.storage.hooks("target").await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "current-integration");
}
