use super::{Pool, Storage};

const SCHEMA:&str = "
CREATE TABLE IF NOT EXISTS lnex_accounts (
 account_id TEXT PRIMARY KEY, budget_clock_ms BIGINT NOT NULL DEFAULT 0 CHECK(budget_clock_ms>=0),
 mutation_window BIGINT NOT NULL DEFAULT 0 CHECK(mutation_window>=0),
 claim_count BIGINT NOT NULL DEFAULT 0 CHECK(claim_count>=0), send_count BIGINT NOT NULL DEFAULT 0 CHECK(send_count>=0));
CREATE TABLE IF NOT EXISTS lnex_devices (
 device_id TEXT PRIMARY KEY, account_id TEXT NOT NULL REFERENCES lnex_accounts(account_id),
 identity_ed25519 BLOB NOT NULL, identity_curve25519 BLOB NOT NULL,
 highest_prekey_id BIGINT NOT NULL DEFAULT 0 CHECK(highest_prekey_id>=0),
 next_ordinal BIGINT NOT NULL DEFAULT 1 CHECK(next_ordinal>=1));
CREATE INDEX IF NOT EXISTS lnex_devices_account ON lnex_devices(account_id);
CREATE TABLE IF NOT EXISTS lnex_prekeys (
 device_id TEXT NOT NULL REFERENCES lnex_devices(device_id), key_id BIGINT NOT NULL CHECK(key_id>0),
 public_key BLOB NOT NULL, PRIMARY KEY(device_id,key_id), UNIQUE(device_id,public_key));
CREATE TABLE IF NOT EXISTS lnex_to_device (
 delivery_id TEXT PRIMARY KEY, recipient_account_id TEXT NOT NULL, recipient_device_id TEXT NOT NULL,
 ordinal BIGINT NOT NULL CHECK(ordinal>0), sender_account_id TEXT NOT NULL, sender_device_id TEXT NOT NULL,
 sender_key BLOB NOT NULL, algorithm TEXT NOT NULL, message_type BIGINT NOT NULL,
 request_id TEXT NOT NULL, ciphertext BLOB NOT NULL,
 UNIQUE(recipient_device_id,ordinal), UNIQUE(sender_account_id,sender_device_id,request_id));
CREATE INDEX IF NOT EXISTS lnex_queue_recipient ON lnex_to_device(recipient_account_id,recipient_device_id,ordinal);
CREATE INDEX IF NOT EXISTS lnex_queue_share ON lnex_to_device(recipient_account_id,recipient_device_id,sender_account_id);
CREATE TABLE IF NOT EXISTS lnex_receipts (
 actor_account_id TEXT NOT NULL, actor_device_id TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('send','claim_prekey')),
 request_id TEXT NOT NULL, body_hash BLOB NOT NULL, result BLOB NOT NULL, created_at BIGINT NOT NULL CHECK(created_at>=0),
 target_device_id TEXT NOT NULL, charged_hour BIGINT NOT NULL CHECK(charged_hour>=0),
 PRIMARY KEY(actor_account_id,actor_device_id,kind,request_id));
CREATE INDEX IF NOT EXISTS lnex_receipts_expiry ON lnex_receipts(actor_account_id,created_at);
CREATE INDEX IF NOT EXISTS lnex_receipts_target ON lnex_receipts(actor_account_id,kind,target_device_id,charged_hour);
CREATE TABLE IF NOT EXISTS lnex_blobs (
 account_id TEXT NOT NULL, device_id TEXT NOT NULL, key TEXT NOT NULL, ciphertext BLOB NOT NULL,
 PRIMARY KEY(account_id,device_id,key));
";
impl Storage {
    /// Installs additive, idempotent Phase 1 schema without changing legacy data.
    pub async fn migrate_phase1(&self) -> anyhow::Result<()> {
        match &self.pool {
            Pool::Sqlite(p) => {
                let mut t = p.begin_with("BEGIN IMMEDIATE").await?;
                sqlx::raw_sql(SCHEMA).execute(&mut *t).await?;
                use sqlx::Row;
                let columns = sqlx::query("PRAGMA table_info(lnex_accounts)")
                    .fetch_all(&mut *t)
                    .await?;
                for name in [
                    "budget_clock_ms",
                    "mutation_window",
                    "claim_count",
                    "send_count",
                ] {
                    if !columns.iter().any(|r| r.get::<String, _>("name") == name) {
                        sqlx::query(sqlx::AssertSqlSafe(format!("ALTER TABLE lnex_accounts ADD COLUMN {name} BIGINT NOT NULL DEFAULT 0 CHECK({name}>=0)"))).execute(&mut *t).await?;
                    }
                }
                t.commit().await?;
            }
            Pool::Postgres(p) => {
                let mut t = p.begin().await?;
                sqlx::raw_sql(sqlx::AssertSqlSafe(SCHEMA.replace("BLOB", "BYTEA")))
                    .execute(&mut *t)
                    .await?;
                for name in [
                    "budget_clock_ms",
                    "mutation_window",
                    "claim_count",
                    "send_count",
                ] {
                    sqlx::query(sqlx::AssertSqlSafe(format!("ALTER TABLE lnex_accounts ADD COLUMN IF NOT EXISTS {name} BIGINT NOT NULL DEFAULT 0 CHECK({name}>=0)"))).execute(&mut *t).await?;
                }
                t.commit().await?;
            }
        }
        Ok(())
    }
}
