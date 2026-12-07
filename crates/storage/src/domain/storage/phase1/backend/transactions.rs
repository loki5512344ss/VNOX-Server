use super::transactions;
use super::{Phase1Actor, Phase1Result, Pool, Storage, ensure, error, internal};
use crate::proto::{DeviceBundle, PublicDevice};
use sqlx::{Postgres, Row, Sqlite, Transaction};

pub(super) enum Value<'a> {
    Text(&'a str),
    Bytes(&'a [u8]),
    Number(i64),
}
impl<'a> From<&'a str> for Value<'a> {
    fn from(v: &'a str) -> Self {
        Self::Text(v)
    }
}
impl<'a> From<&'a String> for Value<'a> {
    fn from(v: &'a String) -> Self {
        Self::Text(v)
    }
}
impl<'a> From<&'a Vec<u8>> for Value<'a> {
    fn from(v: &'a Vec<u8>) -> Self {
        Self::Bytes(v)
    }
}
impl<'a> From<&'a [u8]> for Value<'a> {
    fn from(v: &'a [u8]) -> Self {
        Self::Bytes(v)
    }
}
impl From<i64> for Value<'_> {
    fn from(v: i64) -> Self {
        Self::Number(v)
    }
}

pub(super) enum Record {
    Sqlite(sqlx::sqlite::SqliteRow),
    Postgres(sqlx::postgres::PgRow),
}
impl Record {
    pub fn text(&self, k: &str) -> Phase1Result<String> {
        match self {
            Self::Sqlite(r) => r.try_get(k).map_err(internal),
            Self::Postgres(r) => r.try_get(k).map_err(internal),
        }
    }
    pub fn bytes(&self, k: &str) -> Phase1Result<Vec<u8>> {
        match self {
            Self::Sqlite(r) => r.try_get(k).map_err(internal),
            Self::Postgres(r) => r.try_get(k).map_err(internal),
        }
    }
    pub fn number(&self, k: &str) -> Phase1Result<i64> {
        match self {
            Self::Sqlite(r) => r.try_get(k).map_err(internal),
            Self::Postgres(r) => r.try_get(k).map_err(internal),
        }
    }
}
pub(super) enum Tx {
    Sqlite(Transaction<'static, Sqlite>),
    Postgres(Transaction<'static, Postgres>),
}

macro_rules! query {
    ($tx:expr,$sql:expr,$args:expr,$method:ident) => {{
        let mut q = sqlx::query($sql);
        for v in $args {
            q = match v {
                Value::Text(v) => q.bind(*v),
                Value::Bytes(v) => q.bind(*v),
                Value::Number(v) => q.bind(*v),
            }
        }
        q.$method(&mut **$tx).await.map_err(internal)
    }};
}
impl Tx {
    pub async fn begin(s: &Storage) -> Phase1Result<Self> {
        match &s.pool {
            // Database write reservation precedes every read, across connections/processes.
            Pool::Sqlite(p) => Ok(Self::Sqlite(
                p.begin_with("BEGIN IMMEDIATE").await.map_err(internal)?,
            )),
            Pool::Postgres(p) => Ok(Self::Postgres(p.begin().await.map_err(internal)?)),
        }
    }
    pub async fn rows(
        &mut self,
        sql: &'static str,
        args: &[Value<'_>],
    ) -> Phase1Result<Vec<Record>> {
        match self {
            Self::Sqlite(t) => Ok(query!(t, sql, args, fetch_all)?
                .into_iter()
                .map(Record::Sqlite)
                .collect()),
            Self::Postgres(t) => Ok(query!(t, sql, args, fetch_all)?
                .into_iter()
                .map(Record::Postgres)
                .collect()),
        }
    }
    pub async fn exec(&mut self, sql: &'static str, args: &[Value<'_>]) -> Phase1Result<u64> {
        match self {
            Self::Sqlite(t) => Ok(query!(t, sql, args, execute)?.rows_affected()),
            Self::Postgres(t) => Ok(query!(t, sql, args, execute)?.rows_affected()),
        }
    }
    pub async fn count(&mut self, sql: &'static str, args: &[Value<'_>]) -> Phase1Result<i64> {
        self.rows(sql, args)
            .await?
            .first()
            .ok_or_else(|| error(11))?
            .number("n")
    }
    pub async fn locks(&mut self, accounts: &[&str]) -> Phase1Result<()> {
        let mut accounts = accounts.to_vec();
        accounts.sort_unstable();
        accounts.dedup();
        for account in accounts {
            let n = self
                .exec(
                    "UPDATE lnex_accounts SET account_id=account_id WHERE account_id=$1",
                    args![account],
                )
                .await?;
            ensure(n == 1, 4)?;
        }
        Ok(())
    }
    pub async fn actor(&mut self, a: &Phase1Actor) -> Phase1Result<PublicDevice> {
        let d = self.device(&a.device_id).await?.ok_or_else(|| error(4))?;
        ensure(d.account_id == a.account_id, 5)?;
        Ok(d)
    }
    pub async fn device(&mut self, id: &str) -> Phase1Result<Option<PublicDevice>> {
        self.rows("SELECT account_id,device_id,identity_ed25519,identity_curve25519 FROM lnex_devices WHERE device_id=$1",args![id]).await?.first().map(public_device).transpose()
    }
    pub async fn target(&mut self, account: &str, id: &str) -> Phase1Result<PublicDevice> {
        let d = self.device(id).await?.ok_or_else(|| error(6))?;
        ensure(d.account_id == account, 6)?;
        Ok(d)
    }
    pub async fn commit(self) -> Phase1Result<()> {
        match self {
            Self::Sqlite(t) => t.commit().await.map_err(internal),
            Self::Postgres(t) => t.commit().await.map_err(internal),
        }
    }
}
pub(super) fn public_device(r: &Record) -> Phase1Result<PublicDevice> {
    Ok(PublicDevice {
        account_id: r.text("account_id")?,
        device_id: r.text("device_id")?,
        bundle: Some(DeviceBundle {
            identity_ed25519: r.bytes("identity_ed25519")?,
            identity_curve25519: r.bytes("identity_curve25519")?,
        }),
    })
}
