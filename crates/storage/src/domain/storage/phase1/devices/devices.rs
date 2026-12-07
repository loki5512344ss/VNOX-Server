use super::{
    Phase1Actor, Phase1Result, Storage, bounded, ensure, error, prekeys, transactions, validation,
};
use crate::proto::{
    DeviceListReply, DevicePrekeyCountReply, DeviceRegister, DeviceRegisterReply, DeviceReply,
    DeviceRequest, DeviceResult, device_reply, device_request, device_result,
};
use transactions::Tx;
impl Storage {
    /// Executes one validated public device operation atomically.
    pub async fn phase1_device(
        &self,
        actor: &Phase1Actor,
        request: &DeviceRequest,
    ) -> Phase1Result<DeviceReply> {
        validation::actor(actor)?;
        validation::device(request)?;
        let body = request.body.as_ref().ok_or_else(|| error(1))?;
        let mut t = Tx::begin(self).await?;
        let reply = if let device_request::Body::Register(v) = body {
            register(&mut t, actor, v).await?
        } else {
            t.actor(actor).await?;
            let mut target_resolved = true;
            // Unknown targets never allocate lock rows. Sorted existing-account locks only.
            if let device_request::Body::ClaimPrekey(v) = body {
                // Receipt replay can outlive prekey exhaustion; devices themselves are immutable.
                if t.device(&v.device_id)
                    .await?
                    .is_some_and(|d| d.account_id == v.account_id)
                {
                    t.locks(&[&actor.account_id, &v.account_id]).await?;
                } else {
                    target_resolved = false;
                    t.locks(&[&actor.account_id]).await?;
                }
            } else {
                t.locks(&[&actor.account_id]).await?;
            }
            t.actor(actor).await?;
            match body {
                device_request::Body::List(v) => {
                    let rows=t.rows("SELECT account_id,device_id,identity_ed25519,identity_curve25519 FROM lnex_devices WHERE account_id=$1 ORDER BY device_id LIMIT 17",args![&v.account_id]).await?;
                    ensure(rows.len() <= 16, 11)?;
                    device_reply::Body::List(DeviceListReply {
                        devices: rows
                            .iter()
                            .map(transactions::public_device)
                            .collect::<Phase1Result<_>>()?,
                    })
                }
                device_request::Body::PublishPrekeys(v) => {
                    prekeys::publish(&mut t, actor, v).await?
                }
                device_request::Body::ClaimPrekey(v) => {
                    prekeys::claim(&mut t, actor, &request.request_id, v, target_resolved).await?
                }
                device_request::Body::PrekeyCount(_) => {
                    device_reply::Body::PrekeyCount(DevicePrekeyCountReply {
                        available: prekeys::count(&mut t, &actor.device_id).await?,
                    })
                }
                device_request::Body::Register(_) => return Err(error(11)),
            }
        };
        let reply = bounded(DeviceReply { body: Some(reply) })?;
        bounded(DeviceResult {
            request_id: request.request_id.clone(),
            outcome: Some(device_result::Outcome::Result(reply.clone())),
        })?;
        t.commit().await?;
        Ok(reply)
    }
}
async fn register(
    t: &mut Tx,
    a: &Phase1Actor,
    v: &DeviceRegister,
) -> Phase1Result<device_reply::Body> {
    let b = v.bundle.as_ref().ok_or_else(|| error(1))?;
    t.exec(
        "INSERT INTO lnex_accounts(account_id) VALUES($1) ON CONFLICT(account_id) DO NOTHING",
        args![&a.account_id],
    )
    .await?;
    t.locks(&[&a.account_id]).await?;
    if t.device(&a.device_id).await?.is_none() {
        let n = t
            .count(
                "SELECT COUNT(*) AS n FROM lnex_devices WHERE account_id=$1",
                args![&a.account_id],
            )
            .await?;
        ensure(n < 16, 9)?;
        t.exec("INSERT INTO lnex_devices(device_id,account_id,identity_ed25519,identity_curve25519) VALUES($1,$2,$3,$4) ON CONFLICT(device_id) DO NOTHING",args![&a.device_id,&a.account_id,&b.identity_ed25519,&b.identity_curve25519]).await?;
    }
    let d = t.actor(a).await?;
    ensure(d.bundle.as_ref() == Some(b), 7)?;
    Ok(device_reply::Body::Register(DeviceRegisterReply {
        device: Some(d),
    }))
}
