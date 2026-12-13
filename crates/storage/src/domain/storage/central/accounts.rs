//! Embedded Central storage: account listing and node-admin revocation.

use anyhow::Result;
use sqlx::FromRow;

use super::{Pool, Storage};

/// One account with its device count, as returned by the admin HTTP API.
#[derive(Debug, Clone, FromRow)]
pub struct CentralAccountRow {
    pub id: String,
    pub handle: Option<String>,
    pub display_name: Option<String>,
    pub created_at: i64,
    pub devices: i64,
}

impl Storage {
    /// List all embedded accounts with device counts, oldest first.
    pub async fn list_central_accounts(&self) -> Result<Vec<CentralAccountRow>> {
        match &self.pool {
            Pool::Sqlite(p) => Ok(sqlx::query_as(
                "SELECT a.id, a.handle, a.display_name, a.created_at, \
                 COUNT(d.device_key) AS devices \
                 FROM central_accounts a \
                 LEFT JOIN central_devices d ON d.account_id = a.id \
                 GROUP BY a.id ORDER BY a.created_at ASC, a.id ASC",
            )
            .fetch_all(p)
            .await?),
            Pool::Postgres(p) => Ok(sqlx::query_as(
                "SELECT a.id, a.handle, a.display_name, a.created_at, \
                 COUNT(d.device_key) AS devices \
                 FROM central_accounts a \
                 LEFT JOIN central_devices d ON d.account_id = a.id \
                 GROUP BY a.id ORDER BY a.created_at ASC, a.id ASC",
            )
            .fetch_all(p)
            .await?),
        }
    }

    /// Revoke node_admin from an embedded account. Returns rows removed (0 or 1).
    pub async fn revoke_node_admin(&self, account_id: &str) -> Result<u64> {
        match &self.pool {
            Pool::Sqlite(p) => Ok(
                sqlx::query("DELETE FROM central_admins WHERE account_id = ?")
                    .bind(account_id)
                    .execute(p)
                    .await?
                    .rows_affected(),
            ),
            Pool::Postgres(p) => Ok(sqlx::query(
                "DELETE FROM central_admins WHERE account_id = $1",
            )
            .bind(account_id)
            .execute(p)
            .await?
            .rows_affected()),
        }
    }
}
