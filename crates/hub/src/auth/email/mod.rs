//! Passwordless email sign-in: address normalization, keyed MACs, one-time codes and
//! rate limits. Nothing in this module logs addresses, codes or network sources.

use std::{future::Future, pin::Pin, sync::Arc};

use hmac::{Hmac, Mac};
use sha2::Sha256;

mod attempts;

use super::store::{hash, now};
use crate::mail::templates::Email;

/// Lifetime of a pending code. Also the cookie lifetime of the attempt binding.
pub const CODE_TTL: i64 = 600;
/// Verification tries per issued code, counted before the comparison.
pub const MAX_FAILURES: i64 = 5;
/// Pending attempts kept at once; protects the table from being filled by anonymous traffic.
const MAX_PENDING: i64 = 4096;
const CODE_DIGITS: usize = 8;
/// Resends per chain that may use the reserved global budget.
pub const MAX_RESENDS: i64 = 3;
/// Seconds after which a chain of resends stops qualifying for the reserve.
const CHAIN_LIFETIME: i64 = 1800;

/// Position in a resend chain carried from a claimed attempt to its replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chain {
    resends: i64,
    started: i64,
}

/// Result of [`EmailAuth::reserve_send`].
pub enum Reservation {
    Denied,
    /// `chain` is set when the request replaced a live attempt for the same address.
    Allowed {
        chain: Option<Chain>,
    },
}

/// Delivery boundary. The production implementation is [`crate::mail::Mailer`]; tests
/// inject a recorder so no network traffic or real mail is ever produced.
pub trait CodeSender: Send + Sync {
    fn send<'a>(
        &'a self,
        recipient: &'a str,
        email: Email,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>>;
}

impl CodeSender for crate::mail::Mailer {
    fn send<'a>(
        &'a self,
        recipient: &'a str,
        email: Email,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>> {
        Box::pin(self.deliver(recipient, email))
    }
}

/// Send budgets. Every request that passes validation consumes budget, whether or not
/// delivery later succeeds, so the limits bound SMTP use and address harassment.
#[derive(Clone, Copy)]
pub struct EmailLimits {
    /// Minimum seconds between two codes for the same address.
    pub address_cooldown: i64,
    pub per_address_hour: i64,
    pub per_source_hour: i64,
    pub global_hour: i64,
    /// Extra global budget usable only by resends from a browser that already holds a
    /// live attempt, so exhausting `global_hour` with fresh starts cannot lock out people
    /// who are mid sign-in.
    pub global_resend_reserve: i64,
}

impl Default for EmailLimits {
    fn default() -> Self {
        Self {
            address_cooldown: 60,
            per_address_hour: 5,
            per_source_hour: 10,
            global_hour: 300,
            global_resend_reserve: 100,
        }
    }
}

/// Enabled email sign-in. Holds the server MAC key; deliberately not Debug.
pub struct EmailAuth {
    key: [u8; 32],
    pub sender: Arc<dyn CodeSender>,
    pub limits: EmailLimits,
}

impl EmailAuth {
    pub fn new(key: [u8; 32], sender: Arc<dyn CodeSender>) -> Self {
        Self {
            key,
            sender,
            limits: EmailLimits::default(),
        }
    }

    /// HMAC-SHA256 under the server secret, domain separated and length prefixed so
    /// different field combinations can never produce the same input.
    pub fn mac(&self, domain: &str, parts: &[&str]) -> String {
        // HMAC zero-pads keys shorter than SHA-256's 64-byte block size. The fixed
        // 32-byte server key can therefore be initialized from this padded key directly.
        let mut padded_key = [0; 64];
        padded_key[..self.key.len()].copy_from_slice(&self.key);
        let key = hmac::digest::Key::<Hmac<Sha256>>::from(padded_key);
        let mut mac = <Hmac<Sha256> as hmac::digest::KeyInit>::new(&key);
        for part in std::iter::once(domain).chain(parts.iter().copied()) {
            mac.update(&(part.len() as u64).to_be_bytes());
            mac.update(part.as_bytes());
        }
        hex::encode(mac.finalize().into_bytes())
    }

    fn code_mac(&self, attempt_id: &str, email_mac: &str, code: &str) -> String {
        self.mac("vnox-email-code-v1", &[attempt_id, email_mac, code])
    }

    pub fn email_mac(&self, email: &str) -> String {
        self.mac("vnox-email-address-v1", &[email])
    }

    pub fn source_mac(&self, source: &str) -> String {
        self.mac("vnox-email-source-v1", &[source])
    }
}

/// Uniform eight-digit code from the OS-seeded CSPRNG, using rejection sampling to avoid
/// modulo bias.
pub fn generate_code() -> String {
    use rand::Rng;
    const SPAN: u64 = 10u64.pow(CODE_DIGITS as u32);
    const LIMIT: u64 = u64::MAX - u64::MAX % SPAN;
    loop {
        let mut bytes = [0u8; 8];
        rand::rng().fill_bytes(&mut bytes);
        let value = u64::from_le_bytes(bytes);
        if value < LIMIT {
            return format!("{:0width$}", value % SPAN, width = CODE_DIGITS);
        }
    }
}

/// True for exactly eight ASCII digits.
pub fn valid_code_shape(code: &str) -> bool {
    code.len() == CODE_DIGITS && code.bytes().all(|byte| byte.is_ascii_digit())
}

/// Trims and lowercases an address and accepts a deliberately conservative subset of RFC
/// 5321: ASCII only, a dot-atom local part limited to `[a-z0-9._%+-]`, and a multi-label
/// hostname whose last label is alphabetic (no IP literals). `+tags` are kept, so different
/// tags are different identities. Unusual but legal addresses are rejected rather than
/// risk look-alike or parser-differential identities.
pub fn normalize_email(raw: &str) -> Option<String> {
    let value = raw.trim().to_ascii_lowercase();
    if value.len() > 254 || !value.is_ascii() {
        return None;
    }
    let (local, domain) = value.split_once('@')?;
    if domain.contains('@') || local.is_empty() || local.len() > 64 {
        return None;
    }
    if local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._%+-".contains(&b))
    {
        return None;
    }
    if domain.len() > 253 {
        return None;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return None;
    }
    for label in &labels {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return None;
        }
    }
    let tld = labels[labels.len() - 1];
    if tld.len() < 2 || !tld.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    Some(value)
}
#[cfg(test)]
#[path = "../../../tests/unit/auth/email.rs"]
mod tests;
