use super::{
    Phase1Actor, Phase1Result, Storage, bounded, ensure, error, internal, transactions, validation,
};
use crate::proto::{
    OpaqueBlobDeleteReply, OpaqueBlobGetReply, OpaqueBlobPutReply, OpaqueBlobReply,
    OpaqueBlobRequest, OpaqueBlobResult, opaque_blob_reply, opaque_blob_request,
    opaque_blob_result,
};
use transactions::Tx;
impl Storage {
    /// Executes a private device-scoped opaque ciphertext operation.
    pub async fn phase1_blob(
        &self,
        a: &Phase1Actor,
        r: &OpaqueBlobRequest,
    ) -> Phase1Result<OpaqueBlobReply> {
        validation::actor(a)?;
        validation::blob(r)?;
        let mut t = Tx::begin(self).await?;
        t.actor(a).await?;
        t.locks(&[&a.account_id]).await?;
        t.actor(a).await?;
        let result = match r.body.as_ref().ok_or_else(|| error(1))? {
            opaque_blob_request::Body::Put(v) => {
                let old=t.rows("SELECT CAST(length(ciphertext) AS BIGINT) AS bytes FROM lnex_blobs WHERE account_id=$1 AND device_id=$2 AND key=$3",args![&a.account_id,&a.device_id,&v.key]).await?;
                let old_size = old
                    .first()
                    .map(|r| r.number("bytes"))
                    .transpose()?
                    .unwrap_or(0);
                let delta = i64::try_from(v.ciphertext.len())
                    .map_err(internal)?
                    .checked_sub(old_size)
                    .ok_or_else(|| error(11))?;
                let count_delta = i64::from(old.is_empty());
                quota(&mut t, a, false, count_delta, delta).await?;
                quota(&mut t, a, true, count_delta, delta).await?;
                t.exec("INSERT INTO lnex_blobs(account_id,device_id,key,ciphertext) VALUES($1,$2,$3,$4) ON CONFLICT(account_id,device_id,key) DO UPDATE SET ciphertext=excluded.ciphertext",args![&a.account_id,&a.device_id,&v.key,&v.ciphertext]).await?;
                opaque_blob_reply::Body::Put(OpaqueBlobPutReply { key: v.key.clone() })
            }
            opaque_blob_request::Body::Get(v) => {
                let rows=t.rows("SELECT ciphertext FROM lnex_blobs WHERE account_id=$1 AND device_id=$2 AND key=$3",args![&a.account_id,&a.device_id,&v.key]).await?;
                let ciphertext = rows.first().ok_or_else(|| error(6))?.bytes("ciphertext")?;
                ensure((1..=65536).contains(&ciphertext.len()), 11)?;
                opaque_blob_reply::Body::Get(OpaqueBlobGetReply {
                    key: v.key.clone(),
                    ciphertext,
                })
            }
            opaque_blob_request::Body::Delete(v) => {
                let n = t
                    .exec(
                        "DELETE FROM lnex_blobs WHERE account_id=$1 AND device_id=$2 AND key=$3",
                        args![&a.account_id, &a.device_id, &v.key],
                    )
                    .await?;
                opaque_blob_reply::Body::Delete(OpaqueBlobDeleteReply {
                    key: v.key.clone(),
                    removed: n != 0,
                })
            }
        };
        let reply = bounded(OpaqueBlobReply { body: Some(result) })?;
        bounded(OpaqueBlobResult {
            request_id: r.request_id.clone(),
            outcome: Some(opaque_blob_result::Outcome::Result(reply.clone())),
        })?;
        t.commit().await?;
        Ok(reply)
    }
}
async fn quota(
    t: &mut Tx,
    a: &Phase1Actor,
    device: bool,
    count_delta: i64,
    bytes_delta: i64,
) -> Phase1Result<()> {
    let (sql, args, count_max, bytes_max) = if device {
        (
            "SELECT COUNT(*) AS n,CAST(COALESCE(SUM(length(ciphertext)),0) AS BIGINT) AS bytes FROM lnex_blobs WHERE account_id=$1 AND device_id=$2",
            vec![(&a.account_id).into(), (&a.device_id).into()],
            128,
            1_048_576,
        )
    } else {
        (
            "SELECT COUNT(*) AS n,CAST(COALESCE(SUM(length(ciphertext)),0) AS BIGINT) AS bytes FROM lnex_blobs WHERE account_id=$1",
            vec![(&a.account_id).into()],
            512,
            4_194_304,
        )
    };
    let rows = t.rows(sql, &args).await?;
    let r = rows.first().ok_or_else(|| error(11))?;
    ensure(
        r.number("n")?
            .checked_add(count_delta)
            .is_some_and(|n| (0..=count_max).contains(&n))
            && r.number("bytes")?
                .checked_add(bytes_delta)
                .is_some_and(|n| (0..=bytes_max).contains(&n)),
        9,
    )
}
