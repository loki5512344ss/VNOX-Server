use super::{Pool, Result, Storage};
use tracing::info;

impl Storage {
    pub(super) async fn migrate(&self) -> Result<()> {
        match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query(
                    "CREATE TABLE IF NOT EXISTS messages (
                        id TEXT PRIMARY KEY, channel_id TEXT NOT NULL,
                        sender_id TEXT NOT NULL, content TEXT NOT NULL,
                        timestamp INTEGER NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_msg_ch ON messages (channel_id, timestamp);
                     CREATE TABLE IF NOT EXISTS users (
                        pubkey TEXT PRIMARY KEY, nickname TEXT NOT NULL, first_seen INTEGER NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS channels (
                        id TEXT PRIMARY KEY,
                        name TEXT NOT NULL,
                        kind TEXT NOT NULL DEFAULT 'text',
                        guild_id TEXT,
                        created_at INTEGER NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS bans (
                        pubkey TEXT PRIMARY KEY, reason TEXT, banned_at INTEGER NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS direct_messages (
                        id TEXT PRIMARY KEY,
                        user1_id TEXT NOT NULL,
                        user2_id TEXT NOT NULL,
                        created_at INTEGER NOT NULL,
                        last_message_at INTEGER,
                        unread_count_1 INTEGER NOT NULL DEFAULT 0,
                        unread_count_2 INTEGER NOT NULL DEFAULT 0,
                        UNIQUE(user1_id, user2_id)
                     );
                     CREATE TABLE IF NOT EXISTS dm_messages (
                        id TEXT PRIMARY KEY,
                        dm_id TEXT NOT NULL REFERENCES direct_messages(id),
                        sender_id TEXT NOT NULL,
                        body TEXT NOT NULL,
                        created_at INTEGER NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_dm_msg_dm ON dm_messages(dm_id, created_at);
                     CREATE TABLE IF NOT EXISTS guilds (
                        id TEXT PRIMARY KEY, owner_id TEXT NOT NULL, name TEXT NOT NULL,
                        created_at INTEGER NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS guild_members (
                        guild_id TEXT NOT NULL, user_id TEXT NOT NULL,
                        joined_at INTEGER NOT NULL, PRIMARY KEY(guild_id, user_id)
                     );
                     CREATE INDEX IF NOT EXISTS idx_gm_user ON guild_members(user_id);
                     CREATE TABLE IF NOT EXISTS roles (
                        id TEXT PRIMARY KEY, guild_id TEXT NOT NULL, name TEXT NOT NULL,
                        color TEXT NOT NULL DEFAULT '#ffffff',
                        permissions INTEGER NOT NULL DEFAULT 0,
                        position INTEGER NOT NULL DEFAULT 0,
                        created_at INTEGER NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_roles_guild ON roles(guild_id);
                     CREATE TABLE IF NOT EXISTS invites (
                        id TEXT PRIMARY KEY, guild_id TEXT NOT NULL, creator_id TEXT NOT NULL,
                        code TEXT NOT NULL UNIQUE, max_uses INTEGER,
                        uses INTEGER NOT NULL DEFAULT 0,
                        expires_at INTEGER, created_at INTEGER NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_invites_code ON invites(code);
                     CREATE TABLE IF NOT EXISTS member_roles (
                        guild_id TEXT NOT NULL, user_id TEXT NOT NULL, role_id TEXT NOT NULL,
                        PRIMARY KEY(guild_id, user_id, role_id)
                     );
                     CREATE TABLE IF NOT EXISTS friend_requests (
                        id TEXT PRIMARY KEY, from_user_id TEXT NOT NULL, to_user_id TEXT NOT NULL,
                        status TEXT NOT NULL DEFAULT 'PENDING', created_at INTEGER NOT NULL,
                        UNIQUE(from_user_id, to_user_id)
                     );
                     CREATE TABLE IF NOT EXISTS friendships (
                        user_id_1 TEXT NOT NULL, user_id_2 TEXT NOT NULL,
                        created_at INTEGER NOT NULL, PRIMARY KEY(user_id_1, user_id_2)
                     );
                     CREATE TABLE IF NOT EXISTS read_receipts (
                        channel_id TEXT NOT NULL, user_id TEXT NOT NULL,
                        last_read_message_id TEXT NOT NULL, updated_at INTEGER NOT NULL,
                        PRIMARY KEY(channel_id, user_id)
                     );
                     CREATE TABLE IF NOT EXISTS e2ee_dm_messages (
                        id TEXT PRIMARY KEY,
                        dm_id TEXT NOT NULL,
                        sender_id TEXT NOT NULL,
                        ciphertext BLOB NOT NULL,
                        created_at INTEGER NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_e2ee_dm_msg_dm ON e2ee_dm_messages(dm_id, created_at);
                     CREATE TABLE IF NOT EXISTS blocks (
                        blocker_id TEXT NOT NULL, blocked_id TEXT NOT NULL,
                        created_at INTEGER NOT NULL, PRIMARY KEY(blocker_id, blocked_id)
                     );
                     CREATE TABLE IF NOT EXISTS reactions (
                        message_id TEXT, user_id TEXT, emoji TEXT, created_at INTEGER,
                        PRIMARY KEY(message_id, user_id, emoji)
                     );
                     CREATE TABLE IF NOT EXISTS audit_logs (
                        id TEXT PRIMARY KEY, guild_id TEXT NOT NULL, actor_id TEXT NOT NULL,
                        action TEXT NOT NULL, target_id TEXT,
                        target_type TEXT, reason TEXT, changes TEXT,
                        created_at INTEGER NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_audit_guild ON audit_logs(guild_id, created_at);
                     CREATE TABLE IF NOT EXISTS presences (
                        user_id TEXT PRIMARY KEY,
                        nickname TEXT NOT NULL,
                        status TEXT NOT NULL DEFAULT 'OFFLINE',
                        activity_type TEXT,
                        activity_text TEXT,
                        last_seen INTEGER NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS central_accounts (
                        id TEXT PRIMARY KEY, handle TEXT, display_name TEXT,
                        created_at INTEGER NOT NULL
                     );
                     CREATE UNIQUE INDEX IF NOT EXISTS idx_central_handle ON central_accounts (handle);
                     CREATE TABLE IF NOT EXISTS central_devices (
                        device_key TEXT PRIMARY KEY, account_id TEXT NOT NULL,
                        created_at INTEGER NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_central_devices_account ON central_devices (account_id);
                     CREATE TABLE IF NOT EXISTS central_admins (
                        account_id TEXT PRIMARY KEY, granted_at INTEGER NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS central_invites (
                        code_hash TEXT PRIMARY KEY, handle TEXT,
                        created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL,
                        used_at INTEGER
                     );",
                )
                .execute(p)
                .await?;
            }
            Pool::Postgres(p) => {
                sqlx::query(
                    "CREATE TABLE IF NOT EXISTS messages (
                        id TEXT PRIMARY KEY, channel_id TEXT NOT NULL,
                        sender_id TEXT NOT NULL, content TEXT NOT NULL,
                        timestamp BIGINT NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_msg_ch ON messages (channel_id, timestamp);
                     CREATE TABLE IF NOT EXISTS users (
                        pubkey TEXT PRIMARY KEY, nickname TEXT NOT NULL, first_seen BIGINT NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS channels (
                        id TEXT PRIMARY KEY,
                        name TEXT NOT NULL,
                        kind TEXT NOT NULL DEFAULT 'text',
                        guild_id TEXT,
                        created_at BIGINT NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS bans (
                        pubkey TEXT PRIMARY KEY, reason TEXT, banned_at BIGINT NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS direct_messages (
                        id TEXT PRIMARY KEY,
                        user1_id TEXT NOT NULL,
                        user2_id TEXT NOT NULL,
                        created_at BIGINT NOT NULL,
                        last_message_at BIGINT,
                        unread_count_1 BIGINT NOT NULL DEFAULT 0,
                        unread_count_2 BIGINT NOT NULL DEFAULT 0,
                        UNIQUE(user1_id, user2_id)
                     );
                     CREATE TABLE IF NOT EXISTS dm_messages (
                        id TEXT PRIMARY KEY,
                        dm_id TEXT NOT NULL REFERENCES direct_messages(id),
                        sender_id TEXT NOT NULL,
                        body TEXT NOT NULL,
                        created_at BIGINT NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_dm_msg_dm ON dm_messages(dm_id, created_at);
                     CREATE TABLE IF NOT EXISTS guilds (
                        id TEXT PRIMARY KEY, owner_id TEXT NOT NULL, name TEXT NOT NULL,
                        created_at BIGINT NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS guild_members (
                        guild_id TEXT NOT NULL, user_id TEXT NOT NULL,
                        joined_at BIGINT NOT NULL, PRIMARY KEY(guild_id, user_id)
                     );
                     CREATE INDEX IF NOT EXISTS idx_gm_user ON guild_members(user_id);
                     CREATE TABLE IF NOT EXISTS roles (
                        id TEXT PRIMARY KEY, guild_id TEXT NOT NULL, name TEXT NOT NULL,
                        color TEXT NOT NULL DEFAULT '#ffffff',
                        permissions BIGINT NOT NULL DEFAULT 0,
                        position INTEGER NOT NULL DEFAULT 0,
                        created_at BIGINT NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_roles_guild ON roles(guild_id);
                     CREATE TABLE IF NOT EXISTS invites (
                        id TEXT PRIMARY KEY, guild_id TEXT NOT NULL, creator_id TEXT NOT NULL,
                        code TEXT NOT NULL UNIQUE, max_uses BIGINT,
                        uses BIGINT NOT NULL DEFAULT 0,
                        expires_at BIGINT, created_at BIGINT NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_invites_code ON invites(code);
                     CREATE TABLE IF NOT EXISTS member_roles (
                        guild_id TEXT NOT NULL, user_id TEXT NOT NULL, role_id TEXT NOT NULL,
                        PRIMARY KEY(guild_id, user_id, role_id)
                     );
                     CREATE TABLE IF NOT EXISTS friend_requests (
                        id TEXT PRIMARY KEY, from_user_id TEXT NOT NULL, to_user_id TEXT NOT NULL,
                        status TEXT NOT NULL DEFAULT 'PENDING', created_at BIGINT NOT NULL,
                        UNIQUE(from_user_id, to_user_id)
                     );
                     CREATE TABLE IF NOT EXISTS friendships (
                        user_id_1 TEXT NOT NULL, user_id_2 TEXT NOT NULL,
                        created_at BIGINT NOT NULL, PRIMARY KEY(user_id_1, user_id_2)
                     );
                     CREATE TABLE IF NOT EXISTS read_receipts (
                        channel_id TEXT NOT NULL, user_id TEXT NOT NULL,
                        last_read_message_id TEXT NOT NULL, updated_at BIGINT NOT NULL,
                        PRIMARY KEY(channel_id, user_id)
                     );
                     CREATE TABLE IF NOT EXISTS e2ee_dm_messages (
                        id TEXT PRIMARY KEY,
                        dm_id TEXT NOT NULL,
                        sender_id TEXT NOT NULL,
                        ciphertext BYTEA NOT NULL,
                        created_at BIGINT NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_e2ee_dm_msg_dm ON e2ee_dm_messages(dm_id, created_at);
                     CREATE TABLE IF NOT EXISTS blocks (
                        blocker_id TEXT NOT NULL, blocked_id TEXT NOT NULL,
                        created_at BIGINT NOT NULL, PRIMARY KEY(blocker_id, blocked_id)
                     );
                     CREATE TABLE IF NOT EXISTS reactions (
                        message_id TEXT, user_id TEXT, emoji TEXT, created_at BIGINT,
                        PRIMARY KEY(message_id, user_id, emoji)
                     );
                     CREATE TABLE IF NOT EXISTS audit_logs (
                        id TEXT PRIMARY KEY, guild_id TEXT NOT NULL, actor_id TEXT NOT NULL,
                        action TEXT NOT NULL, target_id TEXT,
                        target_type TEXT, reason TEXT, changes TEXT,
                        created_at BIGINT NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_audit_guild ON audit_logs(guild_id, created_at);
                     CREATE TABLE IF NOT EXISTS presences (
                        user_id TEXT PRIMARY KEY,
                        nickname TEXT NOT NULL,
                        status TEXT NOT NULL DEFAULT 'OFFLINE',
                        activity_type TEXT,
                        activity_text TEXT,
                        last_seen BIGINT NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS central_accounts (
                        id TEXT PRIMARY KEY, handle TEXT, display_name TEXT,
                        created_at BIGINT NOT NULL
                     );
                     CREATE UNIQUE INDEX IF NOT EXISTS idx_central_handle ON central_accounts (handle);
                     CREATE TABLE IF NOT EXISTS central_devices (
                        device_key TEXT PRIMARY KEY, account_id TEXT NOT NULL,
                        created_at BIGINT NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_central_devices_account ON central_devices (account_id);
                     CREATE TABLE IF NOT EXISTS central_admins (
                        account_id TEXT PRIMARY KEY, granted_at BIGINT NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS central_invites (
                        code_hash TEXT PRIMARY KEY, handle TEXT,
                        created_at BIGINT NOT NULL, expires_at BIGINT NOT NULL,
                        used_at BIGINT
                     );",
                )
                .execute(p)
                .await?;
            }
        }

        self.ensure_column("messages", "reply_to", "TEXT").await?;
        Ok(())
    }

    pub(super) async fn ensure_column(
        &self,
        table: &'static str,
        col: &'static str,
        decl: &'static str,
    ) -> Result<()> {
        match &self.pool {
            Pool::Sqlite(p) => {
                use sqlx::AssertSqlSafe;
                type PragmaRow = (i64, String, String, i64, Option<String>, i64);
                let pragma = format!("PRAGMA table_info({table})");
                let rows: Result<Vec<PragmaRow>, _> =
                    sqlx::query_as::<_, PragmaRow>(AssertSqlSafe(pragma.clone()))
                        .fetch_all(p)
                        .await;
                let rows = match rows {
                    Ok(r) => r,
                    Err(e) => {
                        tracing::warn!("ensure_column: PRAGMA failed: {e}");
                        return Ok(());
                    }
                };
                if rows.iter().any(|(_, name, _, _, _, _)| name == col) {
                    return Ok(());
                }
                let alter = format!("ALTER TABLE {table} ADD COLUMN {col} {decl}");
                sqlx::query(AssertSqlSafe(alter)).execute(p).await?;
                info!("storage: added column {table}.{col}");
                Ok(())
            }
            Pool::Postgres(p) => {
                use sqlx::AssertSqlSafe;
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_name=$1 AND column_name=$2)",
                )
                .bind(table)
                .bind(col)
                .fetch_one(p)
                .await?;
                if !exists {
                    let alter = format!("ALTER TABLE {table} ADD COLUMN {col} {decl}");
                    sqlx::query(AssertSqlSafe(alter)).execute(p).await?;
                    info!("storage: added column {table}.{col}");
                }
                Ok(())
            }
        }
    }
}
