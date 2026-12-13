use crate::domain::storage::Storage;
use crate::domain::storage::central::hash_code;

async fn fresh(tag: &str) -> (Storage, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("vnox-central-{tag}-{}.db", uuid::Uuid::new_v4()));
    let storage = Storage::connect_sqlite(&path.to_string_lossy())
        .await
        .unwrap();
    (storage, path)
}

#[tokio::test]
async fn invite_is_single_use_and_expires() {
    let (storage, path) = fresh("single").await;
    let invite = storage
        .create_central_invite(Some("alice".into()), 600, 1000)
        .await
        .unwrap();
    assert_eq!(invite.code.len(), 32);
    assert_eq!(hash_code(&invite.code).len(), 64);

    // First take succeeds, second fails (single-use).
    assert_eq!(
        storage
            .take_central_invite(&invite.code, 1001)
            .await
            .unwrap(),
        Some("alice".to_string())
    );
    assert!(
        storage
            .take_central_invite(&invite.code, 1002)
            .await
            .unwrap()
            .is_none()
    );
    // Wrong code and expired code fail.
    assert!(
        storage
            .take_central_invite("0", 1001)
            .await
            .unwrap()
            .is_none()
    );
    let exp = storage.create_central_invite(None, 10, 1000).await.unwrap();
    assert!(
        storage
            .take_central_invite(&exp.code, 2000)
            .await
            .unwrap()
            .is_none()
    );

    drop(storage);
    let _ = tokio::fs::remove_file(path).await;
}

#[tokio::test]
async fn first_account_becomes_node_admin_and_devices_bind() {
    let (storage, path) = fresh("admin").await;
    assert_eq!(storage.central_account_count().await.unwrap(), 0);
    let id1 = storage
        .create_central_account(Some("op".into()), &"aa".repeat(32), 1000)
        .await
        .unwrap();
    storage.grant_node_admin(&id1).await.unwrap();
    assert!(storage.is_central_admin(&id1).await.unwrap());
    let id2 = storage
        .create_central_account(Some("bob".into()), &"bb".repeat(32), 1000)
        .await
        .unwrap();
    assert!(!storage.is_central_admin(&id2).await.unwrap());
    // Revoke removes only that account's devices.
    assert_eq!(storage.revoke_central_account(&id2).await.unwrap(), 1);

    drop(storage);
    let _ = tokio::fs::remove_file(path).await;
}

#[tokio::test]
async fn list_central_accounts_reports_device_counts() {
    let (storage, path) = fresh("list").await;
    assert!(storage.list_central_accounts().await.unwrap().is_empty());

    let id1 = storage
        .create_central_account(Some("alice".into()), &"aa".repeat(32), 1000)
        .await
        .unwrap();
    let id2 = storage
        .create_central_account(None, &"bb".repeat(32), 1001)
        .await
        .unwrap();
    // A third account without a handle.
    let _ = storage
        .create_central_account(Some("alice2".into()), &"cc".repeat(32), 1002)
        .await;
    let rows = storage.list_central_accounts().await.unwrap();
    assert_eq!(rows.len(), 3);
    let alice = rows.iter().find(|r| r.id == id1).unwrap();
    assert_eq!(alice.handle.as_deref(), Some("alice"));
    assert_eq!(alice.display_name, None);
    assert_eq!(alice.created_at, 1000);
    assert_eq!(alice.devices, 1);
    let anon = rows.iter().find(|r| r.id == id2).unwrap();
    assert_eq!(anon.handle, None);
    assert_eq!(anon.devices, 1);

    // After revoking devices the count drops to zero but the account stays listed.
    assert_eq!(storage.revoke_central_account(&id1).await.unwrap(), 1);
    let rows = storage.list_central_accounts().await.unwrap();
    assert_eq!(rows.iter().find(|r| r.id == id1).unwrap().devices, 0);

    drop(storage);
    let _ = tokio::fs::remove_file(path).await;
}

#[tokio::test]
async fn revoke_node_admin_removes_admin_grant() {
    let (storage, path) = fresh("revoke-admin").await;
    let id = storage
        .create_central_account(Some("op".into()), &"dd".repeat(32), 1000)
        .await
        .unwrap();
    storage.grant_node_admin(&id).await.unwrap();
    assert!(storage.is_central_admin(&id).await.unwrap());
    assert_eq!(storage.revoke_node_admin(&id).await.unwrap(), 1);
    assert!(!storage.is_central_admin(&id).await.unwrap());
    // Revoking again is a no-op.
    assert_eq!(storage.revoke_node_admin(&id).await.unwrap(), 0);

    drop(storage);
    let _ = tokio::fs::remove_file(path).await;
}
