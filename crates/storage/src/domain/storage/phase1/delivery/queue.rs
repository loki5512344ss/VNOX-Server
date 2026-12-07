use super::{
    Phase1Actor, Phase1Result, Storage, bounded, budgets, ensure, error, internal, receipts,
    transactions, validation,
};
use crate::proto::{
    PublicDevice, ToDeviceAckReply, ToDeviceEnvelope, ToDevicePullReply, ToDeviceReply,
    ToDeviceRequest, ToDeviceResult, ToDeviceSend, ToDeviceSendReply, to_device_reply,
    to_device_request, to_device_result,
};
use prost::Message;
use transactions::Tx;
impl Storage {
    /// Sends, reads or acknowledges only the registered actor's durable delivery scope.
    pub async fn phase1_to_device(
        &self,
        a: &Phase1Actor,
        r: &ToDeviceRequest,
    ) -> Phase1Result<ToDeviceReply> {
        validation::actor(a)?;
        validation::queue(r)?;
        let mut t = Tx::begin(self).await?;
        t.actor(a).await?;
        let body = r.body.as_ref().ok_or_else(|| error(1))?;
        let mut target_resolved = true;
        if let to_device_request::Body::Send(v) = body {
            if t.device(&v.recipient_device_id)
                .await?
                .is_some_and(|d| d.account_id == v.recipient_account_id)
            {
                t.locks(&[&a.account_id, &v.recipient_account_id]).await?;
            } else {
                target_resolved = false;
                t.locks(&[&a.account_id]).await?;
            }
        } else {
            t.locks(&[&a.account_id]).await?;
        }
        let sender = t.actor(a).await?;
        let result = match body {
            to_device_request::Body::Send(v) => {
                send(&mut t, a, &sender, &r.request_id, v, target_resolved).await?
            }
            to_device_request::Body::Pull(v) => pull(&mut t, a, &r.request_id, v.limit).await?,
            to_device_request::Body::Ack(v) => {
                let mut removed = 0u32;
                for id in &v.delivery_ids {
                    let n=t.exec("DELETE FROM lnex_to_device WHERE recipient_account_id=$1 AND recipient_device_id=$2 AND delivery_id=$3",args![&a.account_id,&a.device_id,id]).await?;
                    removed = removed
                        .checked_add(u32::try_from(n).map_err(internal)?)
                        .ok_or_else(|| error(11))?;
                }
                to_device_reply::Body::Ack(ToDeviceAckReply { removed })
            }
        };
        let reply = bounded(ToDeviceReply { body: Some(result) })?;
        bounded(ToDeviceResult {
            request_id: r.request_id.clone(),
            outcome: Some(to_device_result::Outcome::Result(reply.clone())),
        })?;
        t.commit().await?;
        Ok(reply)
    }
}
async fn quota(
    t: &mut Tx,
    a: &str,
    d: Option<&str>,
    sender: Option<&str>,
    size: i64,
) -> Phase1Result<()> {
    let (sql, values, count_max, bytes_max) = match (d, sender) {
        (Some(d), Some(s)) => (
            "SELECT COUNT(*) AS n, CAST(COALESCE(SUM(length(ciphertext)),0) AS BIGINT) AS bytes FROM lnex_to_device WHERE recipient_account_id=$1 AND recipient_device_id=$2 AND sender_account_id=$3",
            vec![a.into(), d.into(), s.into()],
            16,
            262_144,
        ),
        (Some(d), None) => (
            "SELECT COUNT(*) AS n, CAST(COALESCE(SUM(length(ciphertext)),0) AS BIGINT) AS bytes FROM lnex_to_device WHERE recipient_account_id=$1 AND recipient_device_id=$2",
            vec![a.into(), d.into()],
            256,
            4_194_304,
        ),
        _ => (
            "SELECT COUNT(*) AS n, CAST(COALESCE(SUM(length(ciphertext)),0) AS BIGINT) AS bytes FROM lnex_to_device WHERE recipient_account_id=$1",
            vec![a.into()],
            2048,
            16_777_216,
        ),
    };
    let rows = t.rows(sql, &values).await?;
    let r = rows.first().ok_or_else(|| error(11))?;
    ensure(
        r.number("n")?
            .checked_add(1)
            .is_some_and(|n| n <= count_max)
            && r.number("bytes")?
                .checked_add(size)
                .is_some_and(|n| n <= bytes_max),
        9,
    )
}
async fn send(
    t: &mut Tx,
    a: &Phase1Actor,
    sender: &PublicDevice,
    id: &str,
    v: &ToDeviceSend,
    target_resolved: bool,
) -> Phase1Result<to_device_reply::Body> {
    let admission = budgets::Admission::load(t, a).await?;
    let receipt = receipts::Receipt::new(a, id, "send", v);
    if let Some(reply) = receipt
        .replay::<ToDeviceReply>(t, admission.clock())
        .await?
    {
        return receipts::send_body(reply);
    }
    ensure(target_resolved, 6)?;
    t.target(&v.recipient_account_id, &v.recipient_device_id)
        .await?;
    let size = i64::try_from(v.ciphertext.len()).map_err(internal)?;
    quota(t, &v.recipient_account_id, None, None, size).await?;
    quota(
        t,
        &v.recipient_account_id,
        Some(&v.recipient_device_id),
        None,
        size,
    )
    .await?;
    quota(
        t,
        &v.recipient_account_id,
        Some(&v.recipient_device_id),
        Some(&a.account_id),
        size,
    )
    .await?;
    let rows = t
        .rows(
            "SELECT next_ordinal FROM lnex_devices WHERE device_id=$1",
            args![&v.recipient_device_id],
        )
        .await?;
    let ordinal = rows
        .first()
        .ok_or_else(|| error(11))?
        .number("next_ordinal")?;
    ensure(ordinal > 0, 11)?;
    let next = ordinal.checked_add(1).ok_or_else(|| error(11))?;
    receipt.capacity(t, admission.clock()).await?;
    admission
        .charge(t, a, &v.recipient_device_id, false)
        .await?;
    let delivery_id = uuid::Uuid::new_v4().to_string();
    let key = &sender
        .bundle
        .as_ref()
        .ok_or_else(|| error(11))?
        .identity_curve25519;
    t.exec(
        "UPDATE lnex_devices SET next_ordinal=$2 WHERE device_id=$1",
        args![&v.recipient_device_id, next],
    )
    .await?;
    t.exec("INSERT INTO lnex_to_device(delivery_id,recipient_account_id,recipient_device_id,ordinal,sender_account_id,sender_device_id,sender_key,algorithm,message_type,request_id,ciphertext) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",args![&delivery_id,&v.recipient_account_id,&v.recipient_device_id,ordinal,&a.account_id,&a.device_id,key,&v.algorithm,i64::from(v.message_type),id,&v.ciphertext]).await?;
    let body = to_device_reply::Body::Send(ToDeviceSendReply {
        delivery_id,
        ordinal: ordinal.to_string(),
    });
    receipt
        .save(
            t,
            &v.recipient_device_id,
            &admission,
            &ToDeviceReply {
                body: Some(body.clone()),
            },
        )
        .await?;
    Ok(body)
}
fn envelope(r: &transactions::Record) -> Phase1Result<ToDeviceEnvelope> {
    let ordinal = r.number("ordinal")?;
    ensure(ordinal > 0, 11)?;
    Ok(ToDeviceEnvelope {
        delivery_id: r.text("delivery_id")?,
        ordinal: ordinal.to_string(),
        sender_account_id: r.text("sender_account_id")?,
        sender_device_id: r.text("sender_device_id")?,
        sender_key: r.bytes("sender_key")?,
        algorithm: r.text("algorithm")?,
        message_type: u32::try_from(r.number("message_type")?).map_err(internal)?,
        ciphertext: r.bytes("ciphertext")?,
    })
}
async fn pull(
    t: &mut Tx,
    a: &Phase1Actor,
    id: &str,
    limit: u32,
) -> Phase1Result<to_device_reply::Body> {
    let rows=t.rows("SELECT delivery_id,ordinal,sender_account_id,sender_device_id,sender_key,algorithm,message_type,ciphertext FROM lnex_to_device WHERE recipient_account_id=$1 AND recipient_device_id=$2 ORDER BY ordinal LIMIT $3",args![&a.account_id,&a.device_id,i64::from(limit)+1]).await?;
    let mut messages = Vec::new();
    for row in rows.iter().take(usize::try_from(limit).map_err(internal)?) {
        messages.push(envelope(row)?);
        // Include has_more=true and ALL outer fields in each incremental candidate.
        let candidate = ToDeviceResult {
            request_id: id.into(),
            outcome: Some(to_device_result::Outcome::Result(ToDeviceReply {
                body: Some(to_device_reply::Body::Pull(ToDevicePullReply {
                    messages: messages.clone(),
                    has_more: true,
                })),
            })),
        };
        if candidate.encoded_len() > 1_048_576 {
            messages.pop();
            ensure(!messages.is_empty(), 11)?;
            break;
        }
        let v = messages.last().ok_or_else(|| error(11))?;
        ensure(
            validation::uuid(&v.delivery_id)
                && validation::uuid(&v.sender_account_id)
                && validation::device_id(&v.sender_device_id)
                && v.sender_key.len() == 32
                && v.algorithm == "ln.encryption.olm.v1"
                && v.message_type <= 1
                && (1..=16384).contains(&v.ciphertext.len()),
            11,
        )?;
    }
    let has_more = rows.len() > messages.len();
    Ok(to_device_reply::Body::Pull(ToDevicePullReply {
        messages,
        has_more,
    }))
}

#[cfg(test)]
#[path = "../../../../../tests/unit/phase1/phase1_transaction_drop.rs"]
mod phase1_transaction_drop;
