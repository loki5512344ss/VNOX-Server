use super::{ServerIdentity};

#[test]
fn gateway_identity_is_private_stable_and_never_replaced() {
    let dir = std::env::temp_dir().join(format!("vnox-private-identity-{}", uuid::Uuid::new_v4()));
    let first = ServerIdentity::load_or_generate(&dir).unwrap();
    let second = ServerIdentity::load_or_generate(&dir).unwrap();
    assert_eq!(first.pubkey_hex(), second.pubkey_hex());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(dir.join("server_identity.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    std::fs::write(dir.join("server_identity.json"), "corrupt").unwrap();
    assert!(ServerIdentity::load_or_generate(&dir).is_err());
    assert_eq!(
        std::fs::read_to_string(dir.join("server_identity.json")).unwrap(),
        "corrupt"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
