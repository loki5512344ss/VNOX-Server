use sqlx::Row;

// Compare every stored field, including receipt bytes, budgets, keys and ordinals.
pub async fn snapshot(pool: &sqlx::SqlitePool) -> Vec<Vec<String>> {
    let mut state = Vec::new();
    for table in [
        "lnex_accounts",
        "lnex_devices",
        "lnex_prekeys",
        "lnex_to_device",
        "lnex_receipts",
    ] {
        let columns = sqlx::query(sqlx::AssertSqlSafe(format!("PRAGMA table_info({table})")))
            .fetch_all(pool)
            .await
            .unwrap();
        let expression = columns
            .iter()
            .map(|r| format!("quote({})", r.get::<String, _>("name")))
            .collect::<Vec<_>>()
            .join(" || '|' || ");
        let rows = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT {expression} AS value FROM {table} ORDER BY value"
        )))
        .fetch_all(pool)
        .await
        .unwrap();
        state.push(rows);
    }
    state
}
