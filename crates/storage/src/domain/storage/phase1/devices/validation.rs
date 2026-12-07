use super::{Phase1Actor, Phase1Result, ensure, error};
use crate::proto::{
    DeviceRequest, OpaqueBlobRequest, ToDeviceRequest, device_request, opaque_blob_request,
    to_device_request,
};
use prost::Message;
use std::collections::HashSet;
pub(super) fn uuid(s: &str) -> bool {
    uuid::Uuid::parse_str(s).is_ok_and(|id| id.hyphenated().to_string() == s)
}
pub(super) fn device_id(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(super) fn actor(a: &Phase1Actor) -> Phase1Result<()> {
    ensure(uuid(&a.account_id) && device_id(&a.device_id), 3)
}
pub(super) fn request<T: Message>(id: &str, r: &T, max: usize) -> Phase1Result<()> {
    ensure(uuid(id) && r.encoded_len() <= max, 1)
}
pub(super) fn counter(s: &str) -> Phase1Result<i64> {
    let n = s.parse::<i64>().map_err(|_| error(1))?;
    ensure(n > 0 && n.to_string() == s, 1)?;
    Ok(n)
}
pub(super) fn blob_key(s: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    !s.is_empty()
        && s.len() <= 64
        && allowed(s.as_bytes()[0])
        && s.bytes().all(|b| allowed(b) || b"._-".contains(&b))
}
pub(super) fn device(r: &DeviceRequest) -> Phase1Result<()> {
    request(&r.request_id, r, 32 * 1024)?;
    match r.body.as_ref().ok_or_else(|| error(1))? {
        device_request::Body::Register(v) => {
            let b = v.bundle.as_ref().ok_or_else(|| error(1))?;
            ensure(
                b.identity_ed25519.len() == 32
                    && b.identity_curve25519.len() == 32
                    && b.encoded_len() <= 256,
                1,
            )
        }
        device_request::Body::List(v) => ensure(uuid(&v.account_id), 1),
        device_request::Body::ClaimPrekey(v) => {
            ensure(uuid(&v.account_id) && device_id(&v.device_id), 1)
        }
        device_request::Body::PrekeyCount(_) => Ok(()),
        device_request::Body::PublishPrekeys(v) => {
            ensure((1..=100).contains(&v.prekeys.len()), 1)?;
            let mut last = 0;
            let mut keys = HashSet::new();
            for k in &v.prekeys {
                let n = counter(&k.key_id)?;
                ensure(n > last && k.key.len() == 32, 1)?;
                ensure(keys.insert(&k.key), 7)?;
                last = n;
            }
            Ok(())
        }
    }
}
pub(super) fn queue(r: &ToDeviceRequest) -> Phase1Result<()> {
    request(&r.request_id, r, 24 * 1024)?;
    match r.body.as_ref().ok_or_else(|| error(1))? {
        to_device_request::Body::Send(v) => ensure(
            uuid(&v.recipient_account_id)
                && device_id(&v.recipient_device_id)
                && v.algorithm == "ln.encryption.olm.v1"
                && v.message_type <= 1
                && (1..=16384).contains(&v.ciphertext.len()),
            1,
        ),
        to_device_request::Body::Pull(v) => ensure((1..=16).contains(&v.limit), 1),
        to_device_request::Body::Ack(v) => {
            let unique: HashSet<_> = v.delivery_ids.iter().collect();
            ensure(
                (1..=64).contains(&v.delivery_ids.len())
                    && unique.len() == v.delivery_ids.len()
                    && v.delivery_ids.iter().all(|s| uuid(s)),
                1,
            )
        }
    }
}
pub(super) fn blob(r: &OpaqueBlobRequest) -> Phase1Result<()> {
    request(&r.request_id, r, 68 * 1024)?;
    let key = match r.body.as_ref().ok_or_else(|| error(1))? {
        opaque_blob_request::Body::Put(v) => {
            ensure((1..=65536).contains(&v.ciphertext.len()), 1)?;
            &v.key
        }
        opaque_blob_request::Body::Get(v) => &v.key,
        opaque_blob_request::Body::Delete(v) => &v.key,
    };
    ensure(blob_key(key), 1)
}
