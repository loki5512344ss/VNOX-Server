use super::{Pool, Storage};
use anyhow::Result;

impl Storage {
    pub async fn migrate_attachments(&self) -> Result<()> {
        let sql = "CREATE TABLE IF NOT EXISTS chat_attachments (id TEXT PRIMARY KEY, channel_id TEXT NOT NULL, sender_id TEXT NOT NULL, mime TEXT NOT NULL, data BYTEA NOT NULL)";
        match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query(sql).execute(p).await?;
            }
            Pool::Postgres(p) => {
                sqlx::query(sql).execute(p).await?;
            }
        }
        Ok(())
    }

    pub async fn get_attachment(
        &self,
        id: &str,
        channel: &str,
    ) -> Result<Option<(String, Vec<u8>)>> {
        Ok(match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query_as("SELECT mime,data FROM chat_attachments WHERE id=? AND channel_id=?")
                    .bind(id)
                    .bind(channel)
                    .fetch_optional(p)
                    .await?
            }
            Pool::Postgres(p) => {
                sqlx::query_as(
                    "SELECT mime,data FROM chat_attachments WHERE id=$1 AND channel_id=$2",
                )
                .bind(id)
                .bind(channel)
                .fetch_optional(p)
                .await?
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn concurrent_uploads_cannot_exceed_sender_quota() -> Result<()> {
        let path = std::env::temp_dir().join(format!("vnox-quota-{}.db", uuid::Uuid::new_v4()));
        let storage = Storage::connect_sqlite(&path.to_string_lossy()).await?;
        if let Pool::Sqlite(pool) = &storage.pool {
            sqlx::query("INSERT INTO chat_attachments(id,channel_id,sender_id,mime,data) VALUES ('existing','one','sender','image/png',zeroblob(66060288))").execute(pool).await?;
        }
        let one = crate::proto::ChatMessage {
            message_id: "one".into(),
            channel_id: "one".into(),
            sender_id: "sender".into(),
            ..Default::default()
        };
        let two = crate::proto::ChatMessage {
            message_id: "two".into(),
            ..one.clone()
        };
        let data = vec![0; 1024 * 1024];
        let (a, b) = tokio::join!(
            storage.save_attachment_message(&one, "a", "image/png", &data),
            storage.save_attachment_message(&two, "b", "image/png", &data)
        );
        assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
        let count = usize::from(storage.get_attachment("a", "one").await?.is_some())
            + usize::from(storage.get_attachment("b", "one").await?.is_some());
        assert_eq!(count, 1);
        drop(storage);
        let _ = tokio::fs::remove_file(path).await;
        Ok(())
    }

    #[tokio::test]
    async fn attachment_bytes_survive_reopen_and_are_channel_scoped() -> Result<()> {
        let path =
            std::env::temp_dir().join(format!("vnox-attachment-{}.db", uuid::Uuid::new_v4()));
        let path_text = path.to_string_lossy();
        let storage = Storage::connect_sqlite(&path_text).await?;
        let msg = crate::proto::ChatMessage {
            message_id: "message".into(),
            channel_id: "one".into(),
            sender_id: "sender".into(),
            content: "vnox-attachment:id".into(),
            ..Default::default()
        };
        assert!(
            storage
                .save_attachment_message(&msg, "id", "image/png", b"test bytes")
                .await?
        );
        assert!(
            storage
                .save_attachment_message(&msg, "orphan", "image/png", b"test bytes")
                .await
                .is_err()
        );
        assert!(storage.get_attachment("orphan", "one").await?.is_none());
        assert!(storage.get_attachment("id", "two").await?.is_none());
        assert!(storage.get_attachment("missing", "one").await?.is_none());
        drop(storage);
        let storage = Storage::connect_sqlite(&path_text).await?;
        assert_eq!(
            storage.get_attachment("id", "one").await?,
            Some(("image/png".into(), b"test bytes".to_vec()))
        );
        drop(storage);
        let _ = tokio::fs::remove_file(path).await;
        Ok(())
    }
}
