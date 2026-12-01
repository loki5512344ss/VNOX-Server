use anyhow::Result;
use ed25519_dalek::{Signature, VerifyingKey};

/// Verify Ed25519 signature from AUTH packet.
pub fn verify_auth(challenge: &[u8], pubkey: &[u8; 32], signature: &[u8; 64]) -> Result<()> {
    let key = VerifyingKey::from_bytes(pubkey).map_err(|_| anyhow::anyhow!("invalid pubkey"))?;
    let sig = Signature::from_bytes(signature);
    key.verify_strict(challenge, &sig)
        .map_err(|_| anyhow::anyhow!("invalid signature"))
}

/// Random 32-byte challenge nonce for HELLO.
pub fn new_challenge() -> [u8; 32] {
    use rand::Rng;
    let mut n = [0u8; 32];
    rand::rng().fill_bytes(&mut n);
    n
}
#[cfg(test)]
mod tests {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/unit/domain_auth.rs"
    ));
}
