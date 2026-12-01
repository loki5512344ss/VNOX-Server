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
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/unit/domain_storage_attachments.rs"
    ));
}
