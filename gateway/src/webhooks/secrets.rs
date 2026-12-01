use anyhow::{Result, bail};
use chacha20poly1305::{
    ChaCha20Poly1305, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use hmac::{Hmac, Mac};
use rand::Rng;
use sha2::{Digest, Sha256};

pub fn new_secret() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}
pub fn digest(secret: &[u8]) -> String {
    hex::encode(Sha256::digest(secret))
}

pub fn seal(master: &[u8; 32], id: &str, secret: &str) -> Result<Vec<u8>> {
    let cipher = ChaCha20Poly1305::new_from_slice(master)
        .map_err(|_| anyhow::anyhow!("invalid webhook key"))?;
    let mut nonce = [0u8; 12];
    rand::rng().fill_bytes(&mut nonce);
    let encrypted = cipher
        .encrypt(
            &Nonce::from(nonce),
            Payload {
                msg: secret.as_bytes(),
                aad: id.as_bytes(),
            },
        )
        .map_err(|_| anyhow::anyhow!("could not protect webhook signing secret"))?;
    Ok([nonce.as_slice(), encrypted.as_slice()].concat())
}

pub fn open(master: &[u8; 32], id: &str, encoded: &[u8]) -> Result<String> {
    if encoded.len() < 28 {
        bail!("invalid protected webhook secret")
    }
    let nonce = <[u8; 12]>::try_from(&encoded[..12])?;
    let cipher = ChaCha20Poly1305::new_from_slice(master)
        .map_err(|_| anyhow::anyhow!("invalid webhook key"))?;
    let plain = cipher
        .decrypt(
            &Nonce::from(nonce),
            Payload {
                msg: &encoded[12..],
                aad: id.as_bytes(),
            },
        )
        .map_err(|_| anyhow::anyhow!("webhook signing secret could not be opened"))?;
    String::from_utf8(plain).map_err(|_| anyhow::anyhow!("invalid webhook signing secret"))
}

pub fn sign(secret: &str, body: &[u8]) -> String {
    const BLOCK_SIZE: usize = 64;
    let key = if secret.len() > BLOCK_SIZE {
        Sha256::digest(secret.as_bytes()).to_vec()
    } else {
        secret.as_bytes().to_vec()
    };
    let mut inner_pad = [0x36; BLOCK_SIZE];
    let mut outer_pad = [0x5c; BLOCK_SIZE];
    for (index, byte) in key.iter().enumerate() {
        inner_pad[index] ^= byte;
        outer_pad[index] ^= byte;
    }

    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(body);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner_digest);
    hex::encode(outer.finalize())
}

pub fn verify(secret: &str, body: &[u8], signature: &str) -> bool {
    let Some(raw) = signature
        .strip_prefix("sha256=")
        .and_then(|s| hex::decode(s).ok())
    else {
        return false;
    };
    let Ok(mut mac) = <Hmac<Sha256> as hmac::digest::KeyInit>::new_from_slice(secret.as_bytes())
    else {
        return false;
    };
    mac.update(body);
    mac.verify_slice(&raw).is_ok()
}
#[cfg(test)]
mod tests {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/unit/webhooks_secrets.rs"
    ));
}
