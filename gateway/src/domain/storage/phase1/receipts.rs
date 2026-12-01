use super::{
    Phase1Actor, Phase1Result, bounded, budgets, ensure, error, internal, transactions, validation,
};
use crate::proto::{DeviceClaimPrekey, DeviceReply, ToDeviceReply, device_reply, to_device_reply};
use prost::Message;
use sha2::{Digest, Sha256};
use transactions::Tx;
const RETENTION: i64 = 604_800_000;

// Stored protobuf decoding alone does not establish a valid success for this operation.
pub(super) fn send_body(reply: ToDeviceReply) -> Phase1Result<to_device_reply::Body> {
    let Some(to_device_reply::Body::Send(v)) = reply.body else {
        return Err(error(11));
    };
    ensure(
        validation::uuid(&v.delivery_id) && validation::counter(&v.ordinal).is_ok(),
        11,
    )?;
    Ok(to_device_reply::Body::Send(v))
}

pub(super) fn claim_body(
    reply: DeviceReply,
    target: &DeviceClaimPrekey,
) -> Phase1Result<device_reply::Body> {
    let Some(device_reply::Body::ClaimPrekey(v)) = reply.body else {
        return Err(error(11));
    };
    let d = v.device.as_ref().ok_or_else(|| error(11))?;
    let b = d.bundle.as_ref().ok_or_else(|| error(11))?;
    let k = v.prekey.as_ref().ok_or_else(|| error(11))?;
    ensure(
        validation::uuid(&d.account_id)
            && validation::device_id(&d.device_id)
            && d.account_id == target.account_id
            && d.device_id == target.device_id
            && b.identity_ed25519.len() == 32
            && b.identity_curve25519.len() == 32
            && validation::counter(&k.key_id).is_ok()
            && k.key.len() == 32,
        11,
    )?;
    Ok(device_reply::Body::ClaimPrekey(v))
}

pub(super) struct Receipt<'a> {
    actor: &'a Phase1Actor,
    id: &'a str,
    kind: &'static str,
    hash: Vec<u8>,
}
impl<'a> Receipt<'a> {
    pub fn new<T: Message>(
        actor: &'a Phase1Actor,
        id: &'a str,
        kind: &'static str,
        body: &T,
    ) -> Self {
        Self {
            actor,
            id,
            kind,
            hash: Sha256::digest(body.encode_to_vec()).to_vec(),
        }
    }
    pub async fn replay<T: Message + Default>(
        &self,
        t: &mut Tx,
        clock: i64,
    ) -> Phase1Result<Option<T>> {
        let a = self.actor;
        let rows=t.rows("SELECT body_hash,result,created_at FROM lnex_receipts WHERE actor_account_id=$1 AND actor_device_id=$2 AND kind=$3 AND request_id=$4",args![&a.account_id,&a.device_id,self.kind,self.id]).await?;
        let Some(r) = rows.first() else {
            return Ok(None);
        };
        let pending = if self.kind == "send" {
            t.count("SELECT COUNT(*) AS n FROM lnex_to_device WHERE sender_account_id=$1 AND sender_device_id=$2 AND request_id=$3",args![&a.account_id,&a.device_id,self.id]).await?>0
        } else {
            false
        };
        let created = r.number("created_at")?;
        ensure(created >= 0, 11)?;
        if clock.saturating_sub(created) >= RETENTION && !pending {
            return Ok(None);
        }
        ensure(r.bytes("body_hash")? == self.hash, 7)?;
        bounded(T::decode(r.bytes("result")?.as_slice()).map_err(internal)?).map(Some)
    }
    pub async fn capacity(&self, t: &mut Tx, clock: i64) -> Phase1Result<()> {
        // Cleanup is rolled back unless the fresh operation, charge and new receipt all commit.
        t.exec("DELETE FROM lnex_receipts WHERE actor_account_id=$1 AND created_at<=$2 AND NOT (kind='send' AND EXISTS (SELECT 1 FROM lnex_to_device q WHERE q.sender_account_id=lnex_receipts.actor_account_id AND q.sender_device_id=lnex_receipts.actor_device_id AND q.request_id=lnex_receipts.request_id))",args![&self.actor.account_id,clock.saturating_sub(RETENTION)]).await?;
        // A negative cutoff must not delete before-epoch entries: clock is nonnegative.
        let n = t
            .count(
                "SELECT COUNT(*) AS n FROM lnex_receipts WHERE actor_account_id=$1",
                args![&self.actor.account_id],
            )
            .await?;
        ensure(n < 4096, 9)
    }
    pub async fn save<T: Message>(
        &self,
        t: &mut Tx,
        target: &str,
        admission: &budgets::Admission,
        result: &T,
    ) -> Phase1Result<()> {
        t.exec("INSERT INTO lnex_receipts(actor_account_id,actor_device_id,kind,request_id,body_hash,result,created_at,target_device_id,charged_hour) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",args![&self.actor.account_id,&self.actor.device_id,self.kind,self.id,&self.hash,&result.encode_to_vec(),admission.clock(),target,admission.hour()]).await?;
        Ok(())
    }
}
