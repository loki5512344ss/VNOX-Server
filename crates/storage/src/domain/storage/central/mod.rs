//! Embedded Central storage: accounts, devices and single-use invite codes.
//! Codes are stored only as SHA-256 hashes; plaintext codes exist only in the
//! admin API response that created them.

use anyhow::Result;
use rand::Rng;
use sha2::{Digest, Sha256};

use super::{Pool, Storage};

#[path = "accounts.rs"]
mod accounts;

pub use accounts::CentralAccountRow;

pub fn hash_code(code: &str) -> String {
    hex::encode(Sha256::digest(code.as_bytes()))
}

/// One-time invite: 32-char code, optional preferred handle, TTL in seconds.
pub struct Invite {
    pub code: String,
    pub handle: Option<String>,
    pub created_at: i64,
    pub expires_at: i64,
}

impl Storage {
    /// Create an invite and return its plaintext code (shown once).
    pub async fn create_central_invite(
        &self,
        handle: Option<String>,
        ttl_secs: i64,
        now: i64,
    ) -> Result<Invite> {
        let code = {
            let mut bytes = [0u8; 24];
            rand::rng().fill_bytes(&mut bytes);
            let mut s = String::with_capacity(32);
            for b in bytes {
                s.push_str(&format!("{b:02x}"));
            }
            s.truncate(32);
            s
        };
        let code_hash = hash_code(&code);
        let created_at = now;
        let expires_at = now + ttl_secs;
        match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query(
                    "INSERT INTO central_invites (code_hash, handle, created_at, expires_at) VALUES (?, ?, ?, ?)",
                )
                .bind(&code_hash)
                .bind(&handle)
                .bind(created_at)
                .bind(expires_at)
                .execute(p)
                .await?;
            }
            Pool::Postgres(p) => {
                sqlx::query(
                    "INSERT INTO central_invites (code_hash, handle, created_at, expires_at) VALUES ($1, $2, $3, $4)",
                )
                .bind(&code_hash)
                .bind(&handle)
                .bind(created_at)
                .bind(expires_at)
                .execute(p)
                .await?;
            }
        }
        Ok(Invite {
            code,
            handle,
            created_at,
            expires_at,
        })
    }

    /// Atomically take an invite: marks it used only if unused and unexpired.
    /// Returns the preferred handle on success.
    pub async fn take_central_invite(&self, code: &str, now: i64) -> Result<Option<String>> {
        let hash = hash_code(code);
        let rows_affected = match &self.pool {
            Pool::Sqlite(p) => sqlx::query(
                "UPDATE central_invites SET used_at = ? WHERE code_hash = ? AND used_at IS NULL AND expires_at > ?",
            )
            .bind(now)
            .bind(&hash)
            .bind(now)
            .execute(p)
            .await?
            .rows_affected(),
            Pool::Postgres(p) => sqlx::query(
                "UPDATE central_invites SET used_at = $1 WHERE code_hash = $2 AND used_at IS NULL AND expires_at > $3",
            )
            .bind(now)
            .bind(&hash)
            .bind(now)
            .execute(p)
            .await?
            .rows_affected(),
        };
        if rows_affected == 0 {
            return Ok(None);
        }
        let handle = match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query_scalar::<_, Option<String>>(
                    "SELECT handle FROM central_invites WHERE code_hash = ?",
                )
                .bind(&hash)
                .fetch_one(p)
                .await?
            }
            Pool::Postgres(p) => {
                sqlx::query_scalar::<_, Option<String>>(
                    "SELECT handle FROM central_invites WHERE code_hash = $1",
                )
                .bind(&hash)
                .fetch_one(p)
                .await?
            }
        };
        Ok(handle)
    }

    /// Create an embedded account and bind the device key to it.
    pub async fn create_central_account(
        &self,
        handle: Option<String>,
        device_key_hex: &str,
        now: i64,
    ) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        match &self.pool {
            Pool::Sqlite(p) => {
                let mut tx = p.begin().await?;
                sqlx::query(
                    "INSERT INTO central_accounts (id, handle, display_name, created_at) VALUES (?, ?, NULL, ?)",
                )
                .bind(&id)
                .bind(&handle)
                .bind(now)
                .execute(&mut *tx)
                .await?;
                sqlx::query(
                    "INSERT INTO central_devices (device_key, account_id, created_at) VALUES (?, ?, ?)",
                )
                .bind(device_key_hex)
                .bind(&id)
                .bind(now)
                .execute(&mut *tx)
                .await?;
                tx.commit().await?;
            }
            Pool::Postgres(p) => {
                let mut tx = p.begin().await?;
                sqlx::query(
                    "INSERT INTO central_accounts (id, handle, display_name, created_at) VALUES ($1, $2, NULL, $3)",
                )
                .bind(&id)
                .bind(&handle)
                .bind(now)
                .execute(&mut *tx)
                .await?;
                sqlx::query(
                    "INSERT INTO central_devices (device_key, account_id, created_at) VALUES ($1, $2, $3)",
                )
                .bind(device_key_hex)
                .bind(&id)
                .bind(now)
                .execute(&mut *tx)
                .await?;
                tx.commit().await?;
            }
        }
        Ok(id)
    }

    /// First account on a fresh embedded node becomes node admin.
    pub async fn central_account_count(&self) -> Result<i64> {
        match &self.pool {
            Pool::Sqlite(p) => sqlx::query_scalar("SELECT COUNT(*) FROM central_accounts")
                .fetch_one(p)
                .await
                .map_err(Into::into),
            Pool::Postgres(p) => sqlx::query_scalar("SELECT COUNT(*) FROM central_accounts")
                .fetch_one(p)
                .await
                .map_err(Into::into),
        }
    }

    pub async fn revoke_central_account(&self, account_id: &str) -> Result<u64> {
        match &self.pool {
            Pool::Sqlite(p) => Ok(
                sqlx::query("DELETE FROM central_devices WHERE account_id = ?")
                    .bind(account_id)
                    .execute(p)
                    .await?
                    .rows_affected(),
            ),
            Pool::Postgres(p) => Ok(sqlx::query(
                "DELETE FROM central_devices WHERE account_id = $1",
            )
            .bind(account_id)
            .execute(p)
            .await?
            .rows_affected()),
        }
    }
}

impl Storage {
    /// Grant node_admin to an embedded account (first account on a fresh node).
    pub async fn grant_node_admin(&self, account_id: &str) -> Result<()> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query(
                    "INSERT OR IGNORE INTO central_admins (account_id, granted_at) VALUES (?, ?)",
                )
                .bind(account_id)
                .bind(now)
                .execute(p)
                .await?;
            }
            Pool::Postgres(p) => {
                sqlx::query(
                    "INSERT INTO central_admins (account_id, granted_at) VALUES ($1, $2) ON CONFLICT (account_id) DO NOTHING",
                )
                .bind(account_id)
                .bind(now)
                .execute(p)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn is_central_admin(&self, account_id: &str) -> Result<bool> {
        let found: Option<(String,)> = match &self.pool {
            Pool::Sqlite(p) => {
                sqlx::query_as("SELECT account_id FROM central_admins WHERE account_id = ?")
                    .bind(account_id)
                    .fetch_optional(p)
                    .await?
            }
            Pool::Postgres(p) => {
                sqlx::query_as("SELECT account_id FROM central_admins WHERE account_id = $1")
                    .bind(account_id)
                    .fetch_optional(p)
                    .await?
            }
        };
        Ok(found.is_some())
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/domain/domain_storage_central.rs"]
mod tests;
