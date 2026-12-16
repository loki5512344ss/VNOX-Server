#[path = "messages/attachments.rs"]
pub mod attachments;
#[path = "central/mod.rs"]
pub mod central;
#[path = "social/dm_unread.rs"]
pub mod dm_unread;
#[path = "social/dms.rs"]
pub mod dms;
#[path = "social/e2ee_dms.rs"]
pub mod e2ee_dms;
#[path = "guilds/repository.rs"]
pub mod guilds;
#[path = "messages/messages.rs"]
pub mod messages;
#[path = "node_features/settings.rs"]
pub mod node_features;
#[path = "phase1/mod.rs"]
pub mod phase1;
#[path = "social/status/presence.rs"]
pub mod presence;
#[path = "social/friends.rs"]
pub mod social;
#[path = "webhooks/mod.rs"]
pub mod webhooks;

use anyhow::Result;
use sqlx::{PgPool, SqlitePool};
use tracing::info;

pub enum Pool {
    Sqlite(SqlitePool),
    Postgres(PgPool),
}

pub struct Storage {
    pub pool: Pool,
}

impl Storage {
    pub async fn connect_sqlite(path: &str) -> Result<Self> {
        if let Some(p) = std::path::Path::new(path).parent() {
            tokio::fs::create_dir_all(p).await?;
        }
        let pool = SqlitePool::connect(&format!("sqlite://{}?mode=rwc", path)).await?;
        let s = Self {
            pool: Pool::Sqlite(pool),
        };
        s.migrate().await?;
        s.migrate_webhooks().await?;
        s.migrate_attachments().await?;
        s.migrate_node_features().await?;
        s.migrate_phase1().await?;
        info!("storage (sqlite): {path}");
        Ok(s)
    }

    pub async fn connect_postgres(url: &str) -> Result<Self> {
        let pool = PgPool::connect(url).await?;
        let s = Self {
            pool: Pool::Postgres(pool),
        };
        s.migrate().await?;
        s.migrate_webhooks().await?;
        s.migrate_attachments().await?;
        s.migrate_node_features().await?;
        s.migrate_phase1().await?;
        info!("storage (postgres): connected");
        Ok(s)
    }

    pub async fn upsert_user(&self, pubkey: &str, nickname: &str) -> Result<()> {
        match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query(
                    "INSERT OR IGNORE INTO users (pubkey,nickname,first_seen) VALUES (?,?,?)",
                )
                .bind(pubkey)
                .bind(nickname)
                .bind(now_ms())
                .execute(p)
                .await?;
            }
            Pool::Postgres(p) => {
                sqlx::query(
                    "INSERT INTO users (pubkey,nickname,first_seen) VALUES ($1,$2,$3) ON CONFLICT (pubkey) DO NOTHING",
                )
                .bind(pubkey)
                .bind(nickname)
                .bind(now_ms())
                .execute(p)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn is_banned(&self, pubkey: &str) -> Result<bool> {
        match &self.pool {
            Pool::Sqlite(p) => Ok(sqlx::query_as::<_, (String,)>(
                "SELECT pubkey FROM bans WHERE pubkey=?",
            )
            .bind(pubkey)
            .fetch_optional(p)
            .await?
            .is_some()),
            Pool::Postgres(p) => Ok(sqlx::query_as::<_, (String,)>(
                "SELECT pubkey FROM bans WHERE pubkey=$1",
            )
            .bind(pubkey)
            .fetch_optional(p)
            .await?
            .is_some()),
        }
    }

    pub async fn append_audit_log(
        &self,
        guild_id: &str,
        actor_id: &str,
        action: &str,
        target_id: Option<&str>,
        target_type: Option<&str>,
        reason: Option<&str>,
    ) -> Result<()> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = now_ms();
        match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query(
                    "INSERT INTO audit_logs (id,guild_id,actor_id,action,target_id,target_type,reason,created_at) \
                     VALUES (?,?,?,?,?,?,?,?)",
                )
                .bind(&id)
                .bind(guild_id)
                .bind(actor_id)
                .bind(action)
                .bind(target_id)
                .bind(target_type)
                .bind(reason)
                .bind(now)
                .execute(p)
                .await?;
            }
            Pool::Postgres(p) => {
                sqlx::query(
                    "INSERT INTO audit_logs (id,guild_id,actor_id,action,target_id,target_type,reason,created_at) \
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
                )
                .bind(&id)
                .bind(guild_id)
                .bind(actor_id)
                .bind(action)
                .bind(target_id)
                .bind(target_type)
                .bind(reason)
                .bind(now)
                .execute(p)
                .await?;
            }
        }
        Ok(())
    }
}

pub(crate) fn generate_invite_code() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let hash = RandomState::new().build_hasher().finish();
    format!("{:08x}", hash % 0x100000000u64)
}

#[derive(Debug, Clone)]
pub struct ChannelRecord {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub guild_id: Option<String>,
    pub created_at: i64,
    pub parent_id: Option<String>,
    pub position: i32,
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[path = "backend/migrations.rs"]
mod migrations;

#[path = "backend/columns.rs"]
mod columns;

#[path = "channels/repository.rs"]
mod channel_repository;
