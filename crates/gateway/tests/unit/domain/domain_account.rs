use super::{CONTEXT, CentralAccountConfig, TrustAnchor, verify};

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
    let verified = verify(
        &sign(value.clone()),
        &[9; 32],
        Some(&TrustAnchor::External(&trust())),
        1001,
    )
    .unwrap();
    assert_eq!(verified.display_name.as_deref(), Some("Central Name"));
    assert!(verified.avatar_url.is_some());
    value["avatar_url"] = json!("https://github.com/avatar");
    assert!(
        verify(
            &sign(value),
            &[9; 32],
            Some(&TrustAnchor::External(&trust())),
            1001
        )
        .unwrap()
        .avatar_url
        .is_none()
    );
}
#[test]
fn trusted_identity_bound_proof_is_accepted() {
    assert!(
        verify(
            &proof(&[9; 32], 1000),
            &[9; 32],
            Some(&TrustAnchor::External(&trust())),
            1001
        )
        .is_ok()
    );
}
#[test]
fn missing_proof_and_missing_trust_fail_closed() {
    assert!(verify(&[], &[9; 32], Some(&TrustAnchor::External(&trust())), 1001).is_err());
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
        assert!(
            verify(
                &sign(value),
                &[9; 32],
                Some(&TrustAnchor::External(&trust())),
                1000
            )
            .is_err()
        );
    }
}
#[test]
fn wrong_identity_issuer_audience_and_signature_are_rejected() {
    assert!(
        verify(
            &proof(&[9; 32], 1000),
            &[8; 32],
            Some(&TrustAnchor::External(&trust())),
            1001
        )
        .is_err()
    );
    for (field, value) in [
        ("issuer", "45cb4c36-7846-41f3-adf6-39e2e208cd50"),
        ("audience", "other"),
        ("subject", "not-a-uuid"),
    ] {
        let mut claims = claims(&[9; 32], 1000);
        claims[field] = json!(value);
        assert!(
            verify(
                &sign(claims),
                &[9; 32],
                Some(&TrustAnchor::External(&trust())),
                1001
            )
            .is_err()
        );
    }
    let mut envelope: Value = serde_json::from_slice(&proof(&[9; 32], 1000)).unwrap();
    envelope["signature"] = json!("00".repeat(64));
    assert!(
        verify(
            &serde_json::to_vec(&envelope).unwrap(),
            &[9; 32],
            Some(&TrustAnchor::External(&trust())),
            1001
        )
        .is_err()
    );
}
#[test]
fn malformed_and_oversized_envelopes_are_rejected() {
    for proof in [b"{}".to_vec(), b"not-json".to_vec(), vec![b' '; 8193]] {
        assert!(
            verify(
                &proof,
                &[9; 32],
                Some(&TrustAnchor::External(&trust())),
                1001
            )
            .is_err()
        );
    }
}

#[test]
fn embedded_issuer_proof_is_accepted_and_foreign_issuer_is_rejected() {
    let dir = std::env::temp_dir().join(format!("vnox-embedded-verify-{}", uuid::Uuid::new_v4()));
    let issuer = crate::central::Issuer::load_or_create(&dir).unwrap();
    let mut value = json!({
        "version":1,
        "issuer":issuer.id.to_string(),
        "subject":"c3ebd30f-6bb4-4c31-9016-bec57e986c93",
        "public_key":hex::encode([9u8; 32]),
        "issued_at":1000,
        "expires_at":1600,
        "audience":"vnox-gateway"
    });
    let raw = serde_json::to_vec(&value).unwrap();
    let signature = issuer.sign_account_claims(&raw);
    let envelope = serde_json::to_vec(&json!({
        "claims":hex::encode(&raw),
        "signature":hex::encode(&signature),
    }))
    .unwrap();
    let anchor = TrustAnchor::Embedded(&issuer);
    let claims = verify(&envelope, &[9; 32], Some(&anchor), 1001).unwrap();
    assert_eq!(claims.account_id, "c3ebd30f-6bb4-4c31-9016-bec57e986c93");
    // Proof signed by the embedded issuer is rejected under external trust and vice versa.
    assert!(
        verify(
            &envelope,
            &[9; 32],
            Some(&TrustAnchor::External(&trust())),
            1001
        )
        .is_err()
    );
    assert!(verify(&proof(&[9; 32], 1000), &[9; 32], Some(&anchor), 1001).is_err());
    // Tampered claims fail.
    value["subject"] = json!("00000000-0000-0000-0000-000000000000");
    let raw2 = serde_json::to_vec(&value).unwrap();
    let envelope2 = serde_json::to_vec(&json!({
        "claims":hex::encode(&raw2),
        "signature":hex::encode(&signature),
    }))
    .unwrap();
    assert!(verify(&envelope2, &[9; 32], Some(&anchor), 1001).is_err());
}
