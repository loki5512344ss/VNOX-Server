// Issuer endpoint, invite creation, auth failures, body limits.

use axum::http::{StatusCode, header};

use crate::support::{TOKEN, body_json, call, harness_embedded, harness_embedded_no_token, harness_external};

#[tokio::test]
async fn issuer_endpoint_returns_issuer_and_public_key() {
    let h = harness_embedded().await;
    let (status, headers, body) = call(h.app.clone(), "GET", "/v1/central/issuer", Some(TOKEN), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get(header::CACHE_CONTROL).unwrap(),
        "no-store",
        "admin responses must be no-store"
    );
    let json = body_json(&body);
    assert_eq!(json["issuer"], h.issuer.id.to_string());
    assert_eq!(json["public_key"], h.issuer.public_key);
}

#[tokio::test]
async fn missing_or_wrong_token_is_401() {
    let h = harness_embedded().await;
    let (status, _, _) = call(h.app.clone(), "GET", "/v1/central/issuer", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "no Authorization header");
    let (status, _, _) = call(h.app.clone(), "GET", "/v1/central/issuer", Some("wrong-token"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "wrong token");
    let (status, _, _) = call(h.app.clone(), "POST", "/v1/central/invites", Some("wrong-token"), Some("{}")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "wrong token on mutation");
}

#[tokio::test]
async fn central_routes_404_outside_embedded_mode_or_without_token() {
    // External mode: routes are not mounted at all.
    let ext = harness_external().await;
    let (status, _, _) = call(ext.app.clone(), "GET", "/v1/central/issuer", Some(TOKEN), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = call(ext.app.clone(), "POST", "/v1/central/invites", Some(TOKEN), Some("{}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Embedded mode without admin_token: still 404.
    let no_tok = harness_embedded_no_token().await;
    let (status, _, _) = call(no_tok.app.clone(), "GET", "/v1/central/issuer", Some(TOKEN), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = call(no_tok.app.clone(), "GET", "/v1/central/accounts", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn create_invite_returns_single_use_code_and_audits() {
    let h = harness_embedded().await;
    let (status, _, body) = call(h.app.clone(), "POST", "/v1/central/invites", Some(TOKEN), Some(r#"{"handle":"alice"}"#)).await;
    assert_eq!(status, StatusCode::CREATED);
    let code = body_json(&body)["code"].as_str().unwrap().to_string();
    assert_eq!(code.len(), 32);
    assert!(code.bytes().all(|b| b.is_ascii_hexdigit()));

    // The code is usable exactly once through the storage layer.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert_eq!(
        h.storage.take_central_invite(&code, now).await.unwrap(),
        Some("alice".to_string())
    );
    assert!(h.storage.take_central_invite(&code, now).await.unwrap().is_none());

    // Mutation is audited with the central-admin actor.
    let log = h.storage.get_audit_log("central", 10).await.unwrap();
    assert!(log
        .iter()
        .any(|r| r.actor_id == "central-admin" && r.action == "central.invite.create"));
}

#[tokio::test]
async fn create_invite_validates_ttl_and_handle() {
    let h = harness_embedded().await;
    for bad in ["{\"ttl\":0}", "{\"ttl\":86401}", "{\"ttl\":-5}"] {
        let (status, _, _) = call(h.app.clone(), "POST", "/v1/central/invites", Some(TOKEN), Some(bad)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "ttl body {bad}");
    }
    let (status, _, _) = call(h.app.clone(), "POST", "/v1/central/invites", Some(TOKEN), Some(r#"{"handle":"bad handle!"}"#)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Boundary values are accepted.
    let (status, _, _) = call(h.app.clone(), "POST", "/v1/central/invites", Some(TOKEN), Some("{\"ttl\":86400}")).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _, _) = call(h.app.clone(), "POST", "/v1/central/invites", Some(TOKEN), Some("{\"ttl\":1}")).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn invite_body_is_limited_to_4_kib() {
    let h = harness_embedded().await;
    let big = format!("{{\"handle\":\"{}\"}}", "a".repeat(5000));
    let (status, _, _) = call(h.app.clone(), "POST", "/v1/central/invites", Some(TOKEN), Some(&big)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}
