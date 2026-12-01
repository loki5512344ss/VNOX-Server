use super::{
    Phase1Actor, Phase1Result, budgets, ensure, error, internal, receipts, transactions, validation,
};
use crate::proto::{
    DeviceClaimPrekey, DeviceClaimPrekeyReply, DevicePublishPrekeys, DevicePublishPrekeysReply,
    DeviceReply, PublicPrekey, device_reply,
};
use transactions::Tx;
pub(super) async fn count(t: &mut Tx, id: &str) -> Phase1Result<u32> {
    let n = t
        .count(
            "SELECT COUNT(*) AS n FROM lnex_prekeys WHERE device_id=$1",
            args![id],
        )
        .await?;
    ensure((0..=100).contains(&n), 11)?;
    u32::try_from(n).map_err(internal)
}
pub(super) async fn publish(
    t: &mut Tx,
    a: &Phase1Actor,
    v: &DevicePublishPrekeys,
) -> Phase1Result<device_reply::Body> {
    let rows = t
        .rows(
            "SELECT highest_prekey_id FROM lnex_devices WHERE device_id=$1",
            args![&a.device_id],
        )
        .await?;
    let highest = rows
        .first()
        .ok_or_else(|| error(11))?
        .number("highest_prekey_id")?;
    let first = validation::counter(&v.prekeys[0].key_id)?;
    ensure(first > highest, 7)?;
    let available = count(t, &a.device_id).await?;
    ensure(
        usize::try_from(available)
            .map_err(internal)?
            .checked_add(v.prekeys.len())
            .is_some_and(|n| n <= 100),
        9,
    )?;
    for k in &v.prekeys {
        let n = t
            .count(
                "SELECT COUNT(*) AS n FROM lnex_prekeys WHERE device_id=$1 AND public_key=$2",
                args![&a.device_id, &k.key],
            )
            .await?;
        ensure(n == 0, 7)?;
    }
    for k in &v.prekeys {
        t.exec(
            "INSERT INTO lnex_prekeys(device_id,key_id,public_key) VALUES($1,$2,$3)",
            args![&a.device_id, validation::counter(&k.key_id)?, &k.key],
        )
        .await?;
    }
    let last = validation::counter(&v.prekeys.last().ok_or_else(|| error(11))?.key_id)?;
    t.exec(
        "UPDATE lnex_devices SET highest_prekey_id=$2 WHERE device_id=$1",
        args![&a.device_id, last],
    )
    .await?;
    Ok(device_reply::Body::PublishPrekeys(
        DevicePublishPrekeysReply {
            available: count(t, &a.device_id).await?,
        },
    ))
}
pub(super) async fn claim(
    t: &mut Tx,
    a: &Phase1Actor,
    id: &str,
    v: &DeviceClaimPrekey,
    target_resolved: bool,
) -> Phase1Result<device_reply::Body> {
    let admission = budgets::Admission::load(t, a).await?;
    let receipt = receipts::Receipt::new(a, id, "claim_prekey", v);
    if let Some(reply) = receipt.replay::<DeviceReply>(t, admission.clock()).await? {
        return receipts::claim_body(reply, v);
    }
    ensure(target_resolved, 6)?;
    let device = t.target(&v.account_id, &v.device_id).await?;
    let rows = t
        .rows(
            "SELECT key_id,public_key FROM lnex_prekeys WHERE device_id=$1 ORDER BY key_id LIMIT 1",
            args![&v.device_id],
        )
        .await?;
    let row = rows.first().ok_or_else(|| error(8))?;
    let key_id = row.number("key_id")?;
    ensure(key_id > 0, 11)?;
    let key = row.bytes("public_key")?;
    ensure(key.len() == 32, 11)?;
    receipt.capacity(t, admission.clock()).await?;
    admission.charge(t, a, &v.device_id, true).await?;
    t.exec(
        "DELETE FROM lnex_prekeys WHERE device_id=$1 AND key_id=$2",
        args![&v.device_id, key_id],
    )
    .await?;
    let body = device_reply::Body::ClaimPrekey(DeviceClaimPrekeyReply {
        device: Some(device),
        prekey: Some(PublicPrekey {
            key_id: key_id.to_string(),
            key,
        }),
    });
    let reply = DeviceReply {
        body: Some(body.clone()),
    };
    receipt.save(t, &v.device_id, &admission, &reply).await?;
    Ok(body)
}
