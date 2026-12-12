use super::Issuer;

fn temp_dir(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "vnox-embedded-issuer-{tag}-{}",
        uuid::Uuid::new_v4()
    ))
}

#[test]
fn issuer_is_created_once_and_stable_across_loads() {
    let dir = temp_dir("stable");
    let first = Issuer::load_or_create(&dir).unwrap();
    let second = Issuer::load_or_create(&dir).unwrap();
    assert_eq!(first.id, second.id);
    assert_eq!(first.public_key, second.public_key);
}

#[test]
fn issuer_signs_and_verifies_account_claims() {
    let dir = temp_dir("sign");
    let issuer = Issuer::load_or_create(&dir).unwrap();
    let claims = br#"{"audience":"vnox-gateway"}"#;
    let signature = issuer.sign_account_claims(claims);
    assert_eq!(signature.len(), 64);
    assert!(issuer.verify_account_claims(claims, &signature));
    assert!(!issuer.verify_account_claims(b"tampered", &signature));
}

#[test]
fn issuer_file_is_private_and_bounded() {
    let dir = temp_dir("perms");
    Issuer::load_or_create(&dir).unwrap();
    let path = dir.join("issuer.json");
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() <= 4096);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn tampered_issuer_file_is_rejected() {
    let dir = temp_dir("tamper");
    let issuer = Issuer::load_or_create(&dir).unwrap();
    let path = dir.join("issuer.json");
    let mut stored: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    stored["public_key"] = serde_json::Value::String("00".repeat(32));
    std::fs::write(&path, serde_json::to_vec(&stored).unwrap()).unwrap();
    let err = Issuer::load_or_create(&dir).unwrap_err();
    assert!(err.to_string().contains("does not match"));
    drop(issuer);
}
