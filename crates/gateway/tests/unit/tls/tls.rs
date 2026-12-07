use super::{
    GatewayConfig, Path, ServerIdentity, Sha256, load_material, server_config, spki_der,
    spki_fingerprint,
};

fn identity(dir: &Path) -> ServerIdentity {
    ServerIdentity::load_or_generate(dir).unwrap()
}

fn temp_dir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("vnox-tls-{}", uuid::Uuid::new_v4()))
}

fn cfg() -> GatewayConfig {
    toml::from_str("bind = \"127.0.0.1:0\"").unwrap()
}

#[test]
fn self_signed_fingerprint_is_sha256_of_identity_spki() {
    let dir = temp_dir();
    let id = identity(&dir);
    let material = load_material(&cfg(), &dir, &id, "chat.example.org").unwrap();
    // SPKI of an Ed25519 key is a fixed 12 byte prefix followed by the 32 byte key.
    let mut spki = vec![
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    ];
    spki.extend_from_slice(&hex::decode(id.pubkey_hex()).unwrap());
    let expected: [u8; 32] = Sha256::digest(&spki).into();
    assert_eq!(material.fingerprint, expected);
    assert_eq!(
        spki_der(material.chain[0].as_ref()).unwrap(),
        spki.as_slice()
    );
    assert!(material.self_signed);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn self_signed_certificate_is_stored_and_reused() {
    let dir = temp_dir();
    let id = identity(&dir);
    let first = load_material(&cfg(), &dir, &id, "127.0.0.1").unwrap();
    let path = dir.join("tls").join("self-signed.pem");
    let stored = std::fs::read(&path).unwrap();
    let second = load_material(&cfg(), &dir, &id, "127.0.0.1").unwrap();
    assert_eq!(first.chain[0], second.chain[0]);
    assert_eq!(std::fs::read(&path).unwrap(), stored);
    // A certificate for a different key is replaced.
    let other = temp_dir();
    let other_id = identity(&other);
    let swapped = load_material(&cfg(), &dir, &other_id, "127.0.0.1").unwrap();
    assert_ne!(swapped.fingerprint, first.fingerprint);
    std::fs::remove_dir_all(dir).unwrap();
    std::fs::remove_dir_all(other).unwrap();
}

#[test]
fn operator_certificate_requires_both_paths() {
    let dir = temp_dir();
    let id = identity(&dir);
    let mut partial = cfg();
    partial.tls_cert_path = Some("/nonexistent/cert.pem".into());
    assert!(load_material(&partial, &dir, &id, "x").is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn operator_certificate_is_loaded_and_fingerprinted() {
    let dir = temp_dir();
    let id = identity(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = rcgen::CertificateParams::new(vec!["chat.example.org".into()])
        .unwrap()
        .self_signed(&key)
        .unwrap();
    let cert_path = dir.join("cert.pem");
    let key_path = dir.join("key.pem");
    std::fs::write(&cert_path, cert.pem()).unwrap();
    std::fs::write(&key_path, key.serialize_pem()).unwrap();
    let mut config = cfg();
    config.tls_cert_path = Some(cert_path.to_string_lossy().into());
    config.tls_key_path = Some(key_path.to_string_lossy().into());
    let material = load_material(&config, &dir, &id, "x").unwrap();
    assert!(!material.self_signed);
    assert_eq!(
        material.fingerprint,
        spki_fingerprint(cert.der().as_ref()).unwrap()
    );
    server_config(material).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn spki_parser_rejects_garbage() {
    assert!(spki_der(&[]).is_err());
    assert!(spki_der(&[0x30, 0x03, 0x01, 0x02]).is_err());
    assert!(spki_der(b"not a certificate").is_err());
}
use sha2::Digest;
