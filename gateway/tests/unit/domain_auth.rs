use super::{verify_auth};

use ed25519_dalek::{Signer, SigningKey};

#[test]
fn verify_auth_accepts_valid_signature() {
    let sk = SigningKey::generate(&mut rand::rng());
    let vk = sk.verifying_key();
    let challenge = [7u8; 32];
    let sig = sk.sign(&challenge);
    verify_auth(&challenge, vk.as_bytes(), &sig.to_bytes()).unwrap();
}

#[test]
fn verify_auth_rejects_tampered_challenge() {
    let sk = SigningKey::generate(&mut rand::rng());
    let vk = sk.verifying_key();
    let challenge = [7u8; 32];
    let sig = sk.sign(&challenge);
    let mut other = challenge;
    other[0] ^= 1;
    assert!(verify_auth(&other, vk.as_bytes(), &sig.to_bytes()).is_err());
}
