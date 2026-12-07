use super::{ChannelRecord, Pool, Result, Storage, now_ms};

impl Storage {
    pub async fn create_channel(
        &self,
        id: &str,
        name: &str,
        kind: &str,
        guild_id: Option<&str>,
    ) -> Result<bool> {
        match &self.pool {
            Pool::Sqlite(p) => {
                let result = sqlx::query(
                    "INSERT OR IGNORE INTO channels (id, name, kind, guild_id, created_at) VALUES (?, ?, ?, ?, ?)",
                )
                .bind(id)
                .bind(name)
                .bind(kind)
                .bind(guild_id)
                .bind(now_ms())
                .execute(p)
                .await?;
                Ok(result.rows_affected() > 0)
            }
            Pool::Postgres(p) => {
                let result = sqlx::query(
                    "INSERT INTO channels (id, name, kind, guild_id, created_at) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (id) DO NOTHING",
                )
                .bind(id)
                .bind(name)
                .bind(kind)
                .bind(guild_id)
                .bind(now_ms())
                .execute(p)
                .await?;
                Ok(result.rows_affected() > 0)
            }
        }
    }

    pub async fn update_channel(&self, id: &str, name: &str) -> Result<bool> {
        match &self.pool {
            Pool::Sqlite(p) => {
                let result = sqlx::query("UPDATE channels SET name=? WHERE id=?")
                    .bind(name)
                    .bind(id)
                    .execute(p)
                    .await?;
                Ok(result.rows_affected() > 0)
            }
            Pool::Postgres(p) => {
                let result = sqlx::query("UPDATE channels SET name=$1 WHERE id=$2")
                    .bind(name)
                    .bind(id)
                    .execute(p)
                    .await?;
                Ok(result.rows_affected() > 0)
            }
        }
    }

    pub async fn delete_channel(&self, id: &str) -> Result<bool> {
        macro_rules! delete {
            ($pool:expr) => {{
                let mut tx = $pool.begin().await?;
                // A category is organizational: removing it never removes child channels.
                sqlx::query("UPDATE channel_layout SET parent_id=NULL WHERE parent_id=$1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("DELETE FROM channel_layout WHERE channel_id=$1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                // Forum FK RESTRICT refuses data loss if a caller omitted the topic guard.
                let changed = sqlx::query("DELETE FROM channels WHERE id=$1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected()
                    > 0;
                tx.commit().await?;
                Ok(changed)
            }};
        }
        match &self.pool {
            Pool::Sqlite(pool) => delete!(pool),
            Pool::Postgres(pool) => delete!(pool),
        }
    }

    pub async fn list_channels(&self) -> Result<Vec<ChannelRecord>> {
        let rows = match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query_as::<_, (String, String, String, Option<String>, i64, Option<String>, i32)>(
                    "SELECT c.id,c.name,c.kind,c.guild_id,c.created_at,l.parent_id,COALESCE(l.position,0) FROM channels c LEFT JOIN channel_layout l ON l.channel_id=c.id",
                )
                .fetch_all(p)
                .await?
            }
            Pool::Postgres(p) => {
                sqlx::query_as::<_, (String, String, String, Option<String>, i64, Option<String>, i32)>(
                    "SELECT c.id,c.name,c.kind,c.guild_id,c.created_at,l.parent_id,COALESCE(l.position,0) FROM channels c LEFT JOIN channel_layout l ON l.channel_id=c.id",
                )
                .fetch_all(p)
                .await?
            }
        };
        Ok(rows
            .into_iter()
            .map(
                |(id, name, kind, guild_id, created_at, parent_id, position)| ChannelRecord {
                    id,
                    name,
                    kind,
                    guild_id,
                    created_at,
                    parent_id,
                    position,
                },
            )
            .collect())
    }
}
