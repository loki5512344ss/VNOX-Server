#[tokio::test]
async fn node_settings_layout_and_topics_survive_reopen_and_cache_load() -> Result<()> {
    let folder = std::env::temp_dir().join(format!("vnox-node-features-{}", id()));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("data.sqlite");
    let path = path.to_str().unwrap();
    let store = Storage::connect_sqlite(path).await?;
    store
        .save_node_settings("Наш сервер", "Описание\nсервера")
        .await?;
    assert!(store.save_node_settings("\ninvalid", "x").await.is_err());
    store
        .create_channel("category", "Group", "category", None)
        .await?;
    store
        .create_channel("forum", "Forum", "forum", None)
        .await?;
    store
        .set_channel_layout("forum", Some("category"), 3)
        .await?;
    let topic = id();
    store
        .forum_create(&topic, &id(), "forum", "Topic", "first", &author())
        .await?;
    if let Pool::Sqlite(pool) = &store.pool {
        pool.close().await;
    }
    let reopened = Storage::connect_sqlite(path).await?;
    assert_eq!(
        reopened.load_node_settings().await?,
        Some(("Наш сервер".into(), "Описание\nсервера".into()))
    );
    let cache = crate::domain::channels::new_store();
    reopened.load_channels_to_cache(&cache).await?;
    let forum = crate::domain::channels::get_channel(&cache, "forum")
        .await
        .unwrap();
    assert_eq!(forum.kind, crate::domain::channels::ChannelKind::Forum);
    assert_eq!(forum.parent_id.as_deref(), Some("category"));
    assert_eq!(forum.position, 3);
    assert_eq!(
        reopened.forum_posts("forum", &topic, 0, 100).await?.len(),
        1
    );
    assert!(reopened.forum_has_topics("forum").await?);
    assert!(!reopened.guild_has_forum_topics("absent").await?);
    if let Pool::Sqlite(pool) = &reopened.pool {
        pool.close().await;
    }
    std::fs::remove_dir_all(folder)?;
    Ok(())
}

#[tokio::test]
async fn invalid_layout_cannot_partially_create_rename_or_materialize_a_bootstrap_channel()
-> Result<()> {
    let store = fixture().await?;
    assert!(
        store
            .create_channel_with_layout("new", "New", "text", None, Some("missing"), 0)
            .await
            .is_err()
    );
    assert!(!store.list_channels().await?.iter().any(|c| c.id == "new"));
    assert!(
        store
            .update_channel_with_layout("forum", "Changed", Some("missing"), 1)
            .await
            .is_err()
    );
    assert_eq!(
        store
            .list_channels()
            .await?
            .iter()
            .find(|c| c.id == "forum")
            .unwrap()
            .name,
        "Forum"
    );
    assert!(
        store
            .update_channel_with_layout("general", "Changed", Some("missing"), 1)
            .await
            .is_err()
    );
    assert!(
        !store
            .list_channels()
            .await?
            .iter()
            .any(|c| c.id == "general")
    );
    Ok(())
}
use super::{ChatMessagePayload, ForumAuthor, Pool, Result, Storage};
use crate::domain::storage::ChannelCache;
