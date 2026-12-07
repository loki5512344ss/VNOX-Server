use super::{
    CHAIN_LIFETIME, CODE_TTL, Chain, EmailAuth, MAX_FAILURES, MAX_PENDING, MAX_RESENDS,
    Reservation, generate_code, hash, now,
};
use sqlx::SqlitePool;
use subtle::ConstantTimeEq;

impl EmailAuth {
    /// Checks every send budget and records the send, in one transaction.
    ///
    /// A request carrying the cookie of a live attempt for the *same address* (fewer than
    /// [`MAX_FAILURES`] failures, fewer than [`MAX_RESENDS`] earlier resends, chain younger
    /// than 30 minutes) claims that attempt by deleting it inside the transaction, which
    /// makes the claim exclusive (parallel resends cannot both win it, chains cannot
    /// branch) and rolls back with the rest if any budget refuses. Only a claimed request
    /// may spend the global reserve.
    pub async fn reserve_send(
        &self,
        pool: &SqlitePool,
        email_mac: &str,
        source_mac: &str,
        browser: Option<&str>,
    ) -> anyhow::Result<Reservation> {
        let t = now();
        let limits = self.limits;
        let mut transaction = pool.begin().await?;
        let claimed: Option<(i64, i64)> = match browser {
            Some(browser) => {
                sqlx::query_as(
                    "DELETE FROM email_attempts WHERE browser_hash=? AND email_mac=? AND expires_at>? \
                     AND failures<? AND resends<? AND chain_started>? RETURNING resends,chain_started",
                )
                .bind(hash(browser))
                .bind(email_mac)
                .bind(t)
                .bind(MAX_FAILURES)
                .bind(MAX_RESENDS)
                .bind(t - CHAIN_LIFETIME)
                .fetch_optional(&mut *transaction)
                .await?
            }
            None => None,
        };
        let global_limit = limits.global_hour
            + if claimed.is_some() {
                limits.global_resend_reserve
            } else {
                0
            };
        let result = sqlx::query(
            "INSERT INTO email_send_log(email_mac,source_mac,sent_at) SELECT ?,?,? WHERE \
             (SELECT COUNT(*) FROM email_send_log WHERE email_mac=? AND sent_at>?)=0 AND \
             (SELECT COUNT(*) FROM email_send_log WHERE email_mac=? AND sent_at>?)<? AND \
             (SELECT COUNT(*) FROM email_send_log WHERE source_mac=? AND sent_at>?)<? AND \
             (SELECT COUNT(*) FROM email_send_log WHERE sent_at>?)<?",
        )
        .bind(email_mac)
        .bind(source_mac)
        .bind(t)
        .bind(email_mac)
        .bind(t - limits.address_cooldown)
        .bind(email_mac)
        .bind(t - 3600)
        .bind(limits.per_address_hour)
        .bind(source_mac)
        .bind(t - 3600)
        .bind(limits.per_source_hour)
        .bind(t - 3600)
        .bind(global_limit)
        .execute(&mut *transaction)
        .await?;
        if result.rows_affected() != 1 {
            transaction.rollback().await?;
            return Ok(Reservation::Denied);
        }
        transaction.commit().await?;
        Ok(Reservation::Allowed {
            chain: claimed.map(|(resends, started)| Chain {
                resends: resends + 1,
                started,
            }),
        })
    }

    /// Stores a new pending attempt, replacing the one bound to the browser's previous
    /// cookie (a resend). Returns the generated code. Fails when capacity is reached.
    pub async fn create_attempt(
        &self,
        pool: &SqlitePool,
        email: &str,
        browser: &str,
        previous_browser: Option<&str>,
        chain: Option<Chain>,
    ) -> anyhow::Result<(String, String)> {
        let mut transaction = pool.begin().await?;
        if let Some(previous) = previous_browser {
            sqlx::query("DELETE FROM email_attempts WHERE browser_hash=?")
                .bind(hash(previous))
                .execute(&mut *transaction)
                .await?;
        }
        let pending: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM email_attempts")
            .fetch_one(&mut *transaction)
            .await?;
        anyhow::ensure!(pending < MAX_PENDING, "email login capacity reached");
        let attempt_id = crate::auth::store::token();
        let code = generate_code();
        let email_mac = self.email_mac(email);
        sqlx::query(
            "INSERT INTO email_attempts(attempt_id,browser_hash,email_mac,code_mac,expires_at,resends,chain_started) VALUES(?,?,?,?,?,?,?)",
        )
        .bind(&attempt_id)
        .bind(hash(browser))
        .bind(&email_mac)
        .bind(self.code_mac(&attempt_id, &email_mac, &code))
        .bind(now() + CODE_TTL)
        .bind(chain.map_or(0, |c| c.resends))
        .bind(chain.map_or_else(now, |c| c.started))
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok((attempt_id, code))
    }

    pub async fn discard_attempt(&self, pool: &SqlitePool, attempt_id: &str) {
        let _ = sqlx::query("DELETE FROM email_attempts WHERE attempt_id=?")
            .bind(attempt_id)
            .execute(pool)
            .await;
    }

    /// Checks a submitted code for the attempt bound to this browser.
    ///
    /// The try counter is incremented by the same atomic statement that selects the row, so
    /// parallel guesses cannot exceed [`MAX_FAILURES`]. A correct code is consumed by a
    /// `DELETE ... RETURNING`: exactly one caller can win it. Every failure mode (missing,
    /// expired, exhausted, wrong address, wrong code) is reported identically.
    pub async fn verify(
        &self,
        pool: &SqlitePool,
        email: &str,
        code: &str,
        browser: &str,
    ) -> anyhow::Result<bool> {
        let row: Option<(String, String, String, i64)> = sqlx::query_as(
            "UPDATE email_attempts SET failures=failures+1 WHERE browser_hash=? AND expires_at>? AND failures<? \
             RETURNING attempt_id,email_mac,code_mac,failures",
        )
        .bind(hash(browser))
        .bind(now())
        .bind(MAX_FAILURES)
        .fetch_optional(pool)
        .await?;
        let Some((attempt_id, stored_email, stored_code, failures)) = row else {
            return Ok(false);
        };
        let email_ok = self
            .email_mac(email)
            .as_bytes()
            .ct_eq(stored_email.as_bytes());
        let code_ok = self
            .code_mac(&attempt_id, &stored_email, code)
            .as_bytes()
            .ct_eq(stored_code.as_bytes());
        if !bool::from(email_ok & code_ok) {
            if failures >= MAX_FAILURES {
                self.discard_attempt(pool, &attempt_id).await;
            }
            return Ok(false);
        }
        let consumed: Option<String> = sqlx::query_scalar(
            "DELETE FROM email_attempts WHERE attempt_id=? AND expires_at>? RETURNING attempt_id",
        )
        .bind(&attempt_id)
        .bind(now())
        .fetch_optional(pool)
        .await?;
        Ok(consumed.is_some())
    }
}
