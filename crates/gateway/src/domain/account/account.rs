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

/// Issuer trust anchor: either the configured external Central operator or the
/// node's own embedded issuer.
pub enum TrustAnchor<'a> {
    External(&'a CentralAccountConfig),
    Embedded(&'a crate::central::Issuer),
}

impl TrustAnchor<'_> {
    fn issuer_uuid(&self) -> Result<uuid::Uuid> {
        match self {
            TrustAnchor::External(cfg) => {
                uuid::Uuid::parse_str(&cfg.issuer).context("invalid Central issuer")
            }
            TrustAnchor::Embedded(issuer) => Ok(issuer.id),
        }
    }

    fn verifying_key(&self) -> Result<VerifyingKey> {
        let hex_key = match self {
            TrustAnchor::External(cfg) => &cfg.public_key,
            TrustAnchor::Embedded(issuer) => &issuer.public_key,
        };
        let bytes: [u8; 32] = hex::decode(hex_key)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid Central issuer key"))?;
        VerifyingKey::from_bytes(&bytes).context("invalid Central issuer key")
    }
}

/// Verify an account proof against the configured issuer trust and the authenticated
/// device key. Returns the Central account UUID; no input key can establish its own trust.
pub fn verify(
    proof: &[u8],
    device_public_key: &[u8; 32],
    trust: Option<&TrustAnchor>,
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
    let key = trust.verifying_key()?;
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
    ensure!(issuer == trust.issuer_uuid()?, "untrusted account issuer");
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
#[path = "../../../tests/unit/domain/domain_account.rs"]
pub(crate) mod tests;
