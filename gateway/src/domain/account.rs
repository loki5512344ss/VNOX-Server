//! Central-issued, identity-bound account proofs required for LNEx admission.
use anyhow::{Context, Result, ensure};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;

use super::config::CentralAccountConfig;

const CONTEXT: &[u8] = b"VNOX-CENTRAL-ACCOUNT-v1\0";
const MAX_PROOF_BYTES: usize = 8192;
const MAX_LIFETIME: i64 = 600;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    claims: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claims {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    avatar_url: Option<String>,
    version: u32,
    issuer: String,
    subject: String,
    public_key: String,
    issued_at: i64,
    expires_at: i64,
    audience: String,
}

#[derive(Debug, Clone)]
pub struct AccountClaims {
    pub issued_at: i64,
    pub account_id: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
}

pub fn safe_avatar_path(path: &str) -> bool {
    path.len() <= 256
        && path.starts_with("/v1/avatars/")
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-".contains(&b))
}

/// Verify an account proof against configured issuer trust and the authenticated device key.
/// Returns the Central account UUID; no input key can establish its own trust.
pub fn verify(
    proof: &[u8],
    device_public_key: &[u8; 32],
    trust: Option<&CentralAccountConfig>,
    now: i64,
) -> Result<AccountClaims> {
    let trust = trust.context("Central account issuer is not configured")?;
    ensure!(
        !proof.is_empty() && proof.len() <= MAX_PROOF_BYTES,
        "missing or oversized account proof"
    );
    let envelope: Envelope = serde_json::from_slice(proof).context("invalid account proof")?;
    let claims_bytes = hex::decode(&envelope.claims).context("invalid account claims encoding")?;
    let signature = Signature::from_slice(&hex::decode(&envelope.signature)?)?;
    let public_key: [u8; 32] = hex::decode(&trust.public_key)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid Central issuer key"))?;
    let key = VerifyingKey::from_bytes(&public_key)?;
    let mut signed = CONTEXT.to_vec();
    signed.extend_from_slice(&claims_bytes);
    key.verify_strict(&signed, &signature)
        .context("invalid account proof signature")?;
    let claims: Claims = serde_json::from_slice(&claims_bytes).context("invalid account claims")?;
    ensure!(
        claims.version == 1 && claims.audience == "vnox-gateway",
        "unsupported account proof"
    );
    let issuer = uuid::Uuid::parse_str(&claims.issuer).context("invalid account issuer")?;
    ensure!(
        issuer == uuid::Uuid::parse_str(&trust.issuer)?,
        "untrusted account issuer"
    );
    let subject = uuid::Uuid::parse_str(&claims.subject).context("invalid account subject")?;
    ensure!(!subject.is_nil(), "invalid account subject");
    ensure!(
        claims.public_key == hex::encode(device_public_key),
        "account proof belongs to another device"
    );
    ensure!(
        claims.issued_at > 0 && claims.issued_at <= now,
        "account proof issued in the future"
    );
    ensure!(claims.expires_at > now, "account proof expired");
    ensure!(
        claims
            .expires_at
            .checked_sub(claims.issued_at)
            .is_some_and(|ttl| ttl > 0 && ttl <= MAX_LIFETIME),
        "invalid account proof lifetime"
    );
    let display_name = claims
        .display_name
        .filter(|name| !name.trim().is_empty() && name.chars().count() <= 64);
    let avatar_url = claims.avatar_url.filter(|path| safe_avatar_path(path));
    Ok(AccountClaims {
        issued_at: claims.issued_at,
        account_id: subject.to_string(),
        display_name,
        avatar_url,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::{Value, json};

    pub(crate) fn issuer_key() -> SigningKey {
        SigningKey::from_bytes(&[73; 32])
    }
    pub(crate) fn trust() -> CentralAccountConfig {
        CentralAccountConfig {
            issuer: "8a1495ae-7174-4d22-94a5-080f61aa1691".into(),
            public_key: hex::encode(issuer_key().verifying_key().to_bytes()),
        }
    }
    pub(crate) fn claims(public_key: &[u8; 32], now: i64) -> Value {
        json!({"version":1,"issuer":trust().issuer,"subject":"c3ebd30f-6bb4-4c31-9016-bec57e986c93","public_key":hex::encode(public_key),"issued_at":now,"expires_at":now+600,"audience":"vnox-gateway"})
    }
    pub(crate) fn sign(claims: Value) -> Vec<u8> {
        let raw = serde_json::to_vec(&claims).unwrap();
        let mut signed = CONTEXT.to_vec();
        signed.extend_from_slice(&raw);
        serde_json::to_vec(&json!({"claims":hex::encode(raw),"signature":hex::encode(issuer_key().sign(&signed).to_bytes())})).unwrap()
    }
    pub(crate) fn proof(public_key: &[u8; 32], now: i64) -> Vec<u8> {
        sign(claims(public_key, now))
    }

    #[test]
    fn signed_profile_is_bound_to_account_and_unsafe_avatar_is_dropped() {
        let mut value = claims(&[9; 32], 1000);
        value["display_name"] = json!("Central Name");
        value["avatar_url"] = json!("/v1/avatars/default/c3ebd30f-6bb4-4c31-9016-bec57e986c93");
        let verified = verify(&sign(value.clone()), &[9; 32], Some(&trust()), 1001).unwrap();
        assert_eq!(verified.display_name.as_deref(), Some("Central Name"));
        assert!(verified.avatar_url.is_some());
        value["avatar_url"] = json!("https://github.com/avatar");
        assert!(
            verify(&sign(value), &[9; 32], Some(&trust()), 1001)
                .unwrap()
                .avatar_url
                .is_none()
        );
    }
    #[test]
    fn trusted_identity_bound_proof_is_accepted() {
        assert!(verify(&proof(&[9; 32], 1000), &[9; 32], Some(&trust()), 1001).is_ok());
    }
    #[test]
    fn missing_proof_and_missing_trust_fail_closed() {
        assert!(verify(&[], &[9; 32], Some(&trust()), 1001).is_err());
        assert!(verify(&proof(&[9; 32], 1000), &[9; 32], None, 1001).is_err());
    }
    #[test]
    fn expiration_future_and_excessive_lifetime_are_rejected() {
        for (issued, expires) in [
            (400, 1000),
            (1001, 1600),
            (1000, 1601),
            (1000, 999),
            (i64::MIN, i64::MAX),
        ] {
            let mut value = claims(&[9; 32], 1000);
            value["issued_at"] = json!(issued);
            value["expires_at"] = json!(expires);
            assert!(verify(&sign(value), &[9; 32], Some(&trust()), 1000).is_err());
        }
    }
    #[test]
    fn wrong_identity_issuer_audience_and_signature_are_rejected() {
        assert!(verify(&proof(&[9; 32], 1000), &[8; 32], Some(&trust()), 1001).is_err());
        for (field, value) in [
            ("issuer", "45cb4c36-7846-41f3-adf6-39e2e208cd50"),
            ("audience", "other"),
            ("subject", "not-a-uuid"),
        ] {
            let mut claims = claims(&[9; 32], 1000);
            claims[field] = json!(value);
            assert!(verify(&sign(claims), &[9; 32], Some(&trust()), 1001).is_err());
        }
        let mut envelope: Value = serde_json::from_slice(&proof(&[9; 32], 1000)).unwrap();
        envelope["signature"] = json!("00".repeat(64));
        assert!(
            verify(
                &serde_json::to_vec(&envelope).unwrap(),
                &[9; 32],
                Some(&trust()),
                1001
            )
            .is_err()
        );
    }
    #[test]
    fn malformed_and_oversized_envelopes_are_rejected() {
        for proof in [b"{}".to_vec(), b"not-json".to_vec(), vec![b' '; 8193]] {
            assert!(verify(&proof, &[9; 32], Some(&trust()), 1001).is_err());
        }
    }
}
