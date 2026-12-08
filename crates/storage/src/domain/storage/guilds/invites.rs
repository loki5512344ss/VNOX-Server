use anyhow::Result;

use super::super::{Pool, Storage};

impl Storage {
    pub async fn accept_invite(
        &self,
        invite_id: &str,
        guild_id: &str,
        user_id: &str,
    ) -> Result<bool> {
        match &self.pool {
            Pool::Sqlite(pool) => {
                let mut transaction = pool.begin().await?;
                let result = sqlx::query(
                    "UPDATE invites SET uses=uses+1 WHERE id=? AND guild_id=? \
                     AND (max_uses IS NULL OR uses < max_uses)",
                )
                .bind(invite_id)
                .bind(guild_id)
                .execute(&mut *transaction)
                .await?;
                if result.rows_affected() == 0 {
                    transaction.rollback().await?;
                    return Ok(false);
                }
                sqlx::query(
                    "INSERT OR IGNORE INTO guild_members (guild_id,user_id,joined_at) VALUES (?,?,?)",
                )
                .bind(guild_id)
                .bind(user_id)
                .bind(super::super::now_ms())
                .execute(&mut *transaction)
                .await?;
                transaction.commit().await?;
            }
            Pool::Postgres(pool) => {
                let mut transaction = pool.begin().await?;
                let result = sqlx::query(
                    "UPDATE invites SET uses=uses+1 WHERE id=$1 AND guild_id=$2 \
                     AND (max_uses IS NULL OR uses < max_uses)",
                )
                .bind(invite_id)
                .bind(guild_id)
                .execute(&mut *transaction)
                .await?;
                if result.rows_affected() == 0 {
                    transaction.rollback().await?;
                    return Ok(false);
                }
                sqlx::query(
                    "INSERT INTO guild_members (guild_id,user_id,joined_at) VALUES ($1,$2,$3) \
                     ON CONFLICT (guild_id,user_id) DO NOTHING",
                )
                .bind(guild_id)
                .bind(user_id)
                .bind(super::super::now_ms())
                .execute(&mut *transaction)
                .await?;
                transaction.commit().await?;
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/domain/domain_storage_invites.rs"]
mod invite_tests;
