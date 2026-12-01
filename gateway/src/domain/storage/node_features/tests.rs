use std::sync::Arc;
fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn author() -> MemberInfo {
    MemberInfo {
        user_id: "device-a".into(),
        account_id: "account-a".into(),
        nickname: "Alice".into(),
        avatar_url: "/v1/avatars/default-v2/11111111-1111-4111-8111-111111111111".into(),
        in_voice: false,
    }
}
async fn fixture() -> Result<Storage> {
    let store = Storage::connect_sqlite(":memory:").await?;
    store
        .create_channel("forum", "Forum", "forum", None)
        .await?;
    Ok(store)
}
#[tokio::test]
async fn forum_creation_reply_and_retries_are_atomic_and_ordered() -> Result<()> {
    let store = fixture().await?;
    let topic = id();
    let first = id();
    let reply = id();
    let (t, p) = store
        .forum_create(&topic, &first, "forum", "Topic", "first", &author())
        .await?;
    assert_eq!(t.reply_count, 0);
    assert_eq!(p.ordinal, 0);
    let retry = store
        .forum_create(&topic, &first, "forum", "Topic", "first", &author())
        .await?;
    assert_eq!(retry.1.message.as_ref().unwrap().message_id, first);
    let (t, p) = store
        .forum_reply(&reply, "forum", &topic, "reply", &author())
        .await?;
    assert_eq!(t.reply_count, 1);
    assert_eq!(p.ordinal, 1);
    let retry = store
        .forum_reply(&reply, "forum", &topic, "reply", &author())
        .await?;
    assert_eq!(retry.0.reply_count, 1);
    let posts = store.forum_posts("forum", &topic, 0, 101).await?;
    assert_eq!(posts.len(), 2);
    assert_eq!(posts.iter().map(|p| p.ordinal).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(
        store.forum_posts("forum", &topic, 1, 1).await?[0]
            .message
            .as_ref()
            .unwrap()
            .content,
        "reply"
    );
    assert_eq!(store.forum_list("forum", 0, 51).await?.len(), 1);
    assert!(
        store
            .forum_posts("another-forum", &topic, 0, 100)
            .await?
            .is_empty()
    );
    assert!(store.forum_topic("another-forum", &topic).await?.is_none());
    let mut other = author();
    other.account_id = "another-account".into();
    assert!(
        store
            .forum_create(&topic, &first, "forum", "Topic", "first", &other)
            .await
            .is_err()
    );
    assert!(
        store
            .forum_reply(&reply, "forum", &topic, "changed", &author())
            .await
            .is_err()
    );
    assert_eq!(
        store
            .forum_topic("forum", &topic)
            .await?
            .unwrap()
            .reply_count,
        1
    );
    Ok(())
}
#[tokio::test]
async fn an_existing_private_chat_message_cannot_be_adopted_or_leave_a_partial_topic() -> Result<()>
{
    let store = fixture().await?;
    let message = id();
    let bad_topic = id();
    store
        .save_message(&ChatMessagePayload {
            message_id: message.clone(),
            channel_id: "private-room".into(),
            sender_id: author().user_id,
            content: "private existing body".into(),
            timestamp: 1,
            edited: false,
            reply_to: None,
        })
        .await?;
    assert!(
        store
            .forum_create(&bad_topic, &message, "forum", "Topic", "first", &author())
            .await
            .is_err()
    );
    assert!(store.forum_topic("forum", &bad_topic).await?.is_none());
    assert!(store.forum_list("forum", 0, 50).await?.is_empty());
    let topic = id();
    store
        .forum_create(&topic, &id(), "forum", "Valid", "first", &author())
        .await?;
    assert!(
        store
            .forum_reply(
                &message,
                "forum",
                &topic,
                "private existing body",
                &author()
            )
            .await
            .is_err()
    );
    assert_eq!(
        store
            .forum_topic("forum", &topic)
            .await?
            .unwrap()
            .reply_count,
        0
    );
    assert_eq!(store.forum_posts("forum", &topic, 0, 100).await?.len(), 1);
    assert_eq!(
        store.get_history("private-room", 10).await?[0].content,
        "private existing body"
    );
    Ok(())
}
#[tokio::test]
async fn category_removal_keeps_child_channels_and_forum_posts_and_invalid_scope_rolls_back()
-> Result<()> {
    let store = fixture().await?;
    store
        .create_channel("category", "Group", "category", None)
        .await?;
    store
        .create_channel("foreign", "Private", "category", Some("guild"))
        .await?;
    store
        .set_channel_layout("forum", Some("category"), 4)
        .await?;
    store
        .set_channel_layout("general", Some("category"), 5)
        .await?;
    assert!(
        store
            .set_channel_layout("forum", Some("foreign"), 2)
            .await
            .is_err()
    );
    assert!(
        store
            .set_channel_layout("category", Some("foreign"), 2)
            .await
            .is_err()
    );
    assert!(
        store
            .set_channel_layout("forum", Some("general"), 2)
            .await
            .is_err()
    );
    assert_eq!(
        store
            .list_channels()
            .await?
            .into_iter()
            .find(|c| c.id == "forum")
            .unwrap()
            .parent_id
            .as_deref(),
        Some("category")
    );
    let topic = id();
    store
        .forum_create(&topic, &id(), "forum", "Topic", "first", &author())
        .await?;
    assert!(store.delete_channel("forum").await.is_err());
    assert_eq!(
        store
            .list_channels()
            .await?
            .into_iter()
            .find(|c| c.id == "forum")
            .unwrap()
            .parent_id
            .as_deref(),
        Some("category")
    );
    assert!(store.delete_channel("category").await?);
    let rows = store.list_channels().await?;
    assert!(
        rows.iter()
            .any(|c| c.id == "forum" && c.parent_id.is_none())
    );
    assert!(
        rows.iter()
            .any(|c| c.id == "general" && c.parent_id.is_none())
    );
    assert_eq!(store.forum_posts("forum", &topic, 0, 100).await?.len(), 1);
    Ok(())
}
#[tokio::test]
async fn concurrent_replies_and_duplicate_creates_have_one_total_order() -> Result<()> {
    let store = Arc::new(fixture().await?);
    let topic = id();
    let first = id();
    let a = author();
    let (left, right) = tokio::join!(
        store.forum_create(&topic, &first, "forum", "Topic", "first", &a),
        store.forum_create(&topic, &first, "forum", "Topic", "first", &a)
    );
    left?;
    right?;
    let mut workers = Vec::new();
    for index in 0..12 {
        let store = store.clone();
        let topic = topic.clone();
        workers.push(tokio::spawn(async move {
            store
                .forum_reply(&id(), "forum", &topic, &format!("reply {index}"), &author())
                .await
        }));
    }
    for worker in workers {
        worker.await??;
    }
    let posts = store.forum_posts("forum", &topic, 0, 100).await?;
    assert_eq!(posts.len(), 13);
    assert_eq!(
        posts.iter().map(|post| post.ordinal).collect::<Vec<_>>(),
        (0..=12).collect::<Vec<_>>()
    );
    assert_eq!(
        store
            .forum_topic("forum", &topic)
            .await?
            .unwrap()
            .reply_count,
        12
    );
    Ok(())
}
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
use super::{ChatMessagePayload, MemberInfo, Pool, Result, Storage};
