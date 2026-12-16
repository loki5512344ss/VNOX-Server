use super::{Pool, Result, Storage};
use tracing::info;

impl Storage {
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
