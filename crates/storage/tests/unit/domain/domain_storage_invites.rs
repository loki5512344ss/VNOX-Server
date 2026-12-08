use crate::domain::storage::Storage;

#[tokio::test]
async fn concurrent_last_use_consumes_only_one_invite_use() -> anyhow::Result<()> {
    let path = std::env::temp_dir().join(format!("vnox-invite-{}.db", uuid::Uuid::new_v4()));
    let storage = Storage::connect_sqlite(&path.to_string_lossy()).await?;
    let guild_id = storage.create_guild("owner", "test guild").await?;
    let invite = storage
        .create_invite(&guild_id, "owner", Some(1), None)
        .await?;

    let (first, second) = tokio::join!(
        storage.accept_invite(&invite.id, &guild_id, "first"),
        storage.accept_invite(&invite.id, &guild_id, "second")
    );
    assert_eq!(usize::from(first?) + usize::from(second?), 1);

    let stored = storage
        .get_invite_by_code(&invite.code)
        .await?
        .expect("invite remains available after its last use");
    assert_eq!(stored.uses, 1);
    assert_eq!(storage.list_guild_members(&guild_id).await?.len(), 2);

    drop(storage);
    let _ = tokio::fs::remove_file(path).await;
    Ok(())
}
