// Account listing, device revocation, node-admin grant/revoke.

use axum::http::StatusCode;

use crate::support::{TOKEN, body_json, call, harness_embedded};

async fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

#[tokio::test]
async fn accounts_list_shows_devices_and_revoke_removes_them() {
    let h = harness_embedded().await;
    let id = h
        .storage
        .create_central_account(Some("bob".into()), &"ab".repeat(32), now_secs().await)
        .await
        .unwrap();

    let (status, _, body) = call(h.app.clone(), "GET", "/v1/central/accounts", Some(TOKEN), None).await;
    assert_eq!(status, StatusCode::OK);
    let accounts = body_json(&body)["accounts"].as_array().unwrap().clone();
    let entry = accounts.iter().find(|a| a["id"] == id).unwrap().clone();
    assert_eq!(entry["handle"], "bob");
    assert_eq!(entry["devices"], 1);
    assert!(entry["created_at"].is_i64());
    assert!(entry.get("display_name").unwrap().is_null());

    let (status, _, body) = call(
        h.app.clone(),
        "POST",
        &format!("/v1/central/accounts/{id}/revoke"),
        Some(TOKEN),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body_json(&body)["revoked_devices"], 1);

    let (_, _, body) = call(h.app.clone(), "GET", "/v1/central/accounts", Some(TOKEN), None).await;
    let accounts = body_json(&body)["accounts"].as_array().unwrap().clone();
    let entry = accounts.iter().find(|a| a["id"] == id).unwrap();
    assert_eq!(entry["devices"], 0, "devices revoked but account still listed");

    // Revoking an unknown account is a 404.
    let (status, _, _) = call(
        h.app.clone(),
        "POST",
        "/v1/central/accounts/00000000-0000-0000-0000-000000000000/revoke",
        Some(TOKEN),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The revoke mutation is audited.
    let log = h.storage.get_audit_log("central", 10).await.unwrap();
    assert!(log
        .iter()
        .any(|r| r.actor_id == "central-admin"
            && r.action == "central.account.revoke"
            && r.target_id.as_deref() == Some(id.as_str())));
}

#[tokio::test]
async fn admin_grant_and_revoke_toggle_node_admin() {
    let h = harness_embedded().await;
    let id = h
        .storage
        .create_central_account(Some("op".into()), &"cd".repeat(32), now_secs().await)
        .await
        .unwrap();
    assert!(!h.storage.is_central_admin(&id).await.unwrap());

    let (status, _, body) = call(
        h.app.clone(),
        "POST",
        &format!("/v1/central/accounts/{id}/admin"),
        Some(TOKEN),
        Some(r#"{"grant":true}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body_json(&body)["node_admin"], true);
    assert!(h.storage.is_central_admin(&id).await.unwrap());

    let (status, _, body) = call(
        h.app.clone(),
        "POST",
        &format!("/v1/central/accounts/{id}/admin"),
        Some(TOKEN),
        Some(r#"{"grant":false}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body_json(&body)["node_admin"], false);
    assert!(!h.storage.is_central_admin(&id).await.unwrap());

    // Unknown account → 404; malformed body → 400.
    let (status, _, _) = call(
        h.app.clone(),
        "POST",
        "/v1/central/accounts/00000000-0000-0000-0000-000000000000/admin",
        Some(TOKEN),
        Some(r#"{"grant":true}"#),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = call(
        h.app.clone(),
        "POST",
        &format!("/v1/central/accounts/{id}/admin"),
        Some(TOKEN),
        Some(r#"{"grant":"yes"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY /* malformed JSON body */);

    // Both mutations are audited.
    let log = h.storage.get_audit_log("central", 10).await.unwrap();
    assert!(log.iter().any(|r| r.action == "central.account.admin_grant"));
    assert!(log.iter().any(|r| r.action == "central.account.admin_revoke"));
}
