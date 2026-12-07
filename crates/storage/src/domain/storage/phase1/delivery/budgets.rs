use super::{Phase1Actor, Phase1Result, ensure, error, transactions, wall_ms};
use transactions::Tx;

pub(super) fn checked_wall_ms(ms: u128) -> Phase1Result<i64> {
    i64::try_from(ms).map_err(super::internal)
}

#[derive(Clone, Copy, Debug)]
struct Budget {
    clock: i64,
    window: i64,
    claims: i64,
    sends: i64,
}
impl Budget {
    fn advance(self, wall: i64) -> Phase1Result<Self> {
        ensure(
            self.clock >= 0 && self.window >= 0 && self.claims >= 0 && self.sends >= 0,
            11,
        )?;
        let clock = wall.max(0).max(self.clock);
        let window = clock / 600_000;
        ensure(window >= self.window, 11)?;
        Ok(Self {
            clock,
            window,
            claims: if window > self.window { 0 } else { self.claims },
            sends: if window > self.window { 0 } else { self.sends },
        })
    }
    fn hour(self) -> i64 {
        self.clock / 3_600_000
    }
    fn charge(mut self, claim: bool) -> Phase1Result<Self> {
        let (n, max) = if claim {
            (&mut self.claims, 16)
        } else {
            (&mut self.sends, 64)
        };
        let next = n.checked_add(1).ok_or_else(|| error(11))?;
        ensure(next <= max, 10)?;
        *n = next;
        Ok(self)
    }
}
pub(super) struct Admission {
    budget: Budget,
}
fn target_admission(count: i64) -> Phase1Result<()> {
    ensure(count >= 0, 11)?;
    let next = count.checked_add(1).ok_or_else(|| error(11))?;
    ensure(next <= 2, 10)
}
impl Admission {
    pub async fn load(t: &mut Tx, a: &Phase1Actor) -> Phase1Result<Self> {
        let rows=t.rows("SELECT budget_clock_ms,mutation_window,claim_count,send_count FROM lnex_accounts WHERE account_id=$1",args![&a.account_id]).await?;
        let r = rows.first().ok_or_else(|| error(11))?;
        Ok(Self {
            budget: Budget {
                clock: r.number("budget_clock_ms")?,
                window: r.number("mutation_window")?,
                claims: r.number("claim_count")?,
                sends: r.number("send_count")?,
            }
            .advance(wall_ms()?)?,
        })
    }
    pub fn clock(&self) -> i64 {
        self.budget.clock
    }
    pub fn hour(&self) -> i64 {
        self.budget.hour()
    }
    pub async fn charge(
        &self,
        t: &mut Tx,
        a: &Phase1Actor,
        target: &str,
        claim: bool,
    ) -> Phase1Result<()> {
        let b = self.budget.charge(claim)?;
        if claim {
            let n=t.count("SELECT COUNT(*) AS n FROM lnex_receipts WHERE actor_account_id=$1 AND kind='claim_prekey' AND target_device_id=$2 AND charged_hour=$3",args![&a.account_id,target,b.hour()]).await?;
            target_admission(n)?;
        }
        t.exec("UPDATE lnex_accounts SET budget_clock_ms=$2,mutation_window=$3,claim_count=$4,send_count=$5 WHERE account_id=$1",args![&a.account_id,b.clock,b.window,b.claims,b.sends]).await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../../../tests/unit/phase1/phase1_budgets.rs"]
mod phase1_budgets;
