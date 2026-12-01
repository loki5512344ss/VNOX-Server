
use super::{SigningKey, StoredIdentity, Uuid, load_or_create_secret, persist_new_identity};

#[test]
fn generated_secret_is_stable_private_and_validated() {
    let directory = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let first = load_or_create_secret(directory.path(), "s.key").unwrap();
    assert_eq!(
        first,
        load_or_create_secret(directory.path(), "s.key").unwrap()
    );
    assert_ne!(first, [0; 32]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(directory.path().join("s.key"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0);
    }
    std::fs::write(directory.path().join("bad.key"), "zz").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            directory.path().join("bad.key"),
            std::fs::Permissions::from_mode(0o600),
        )
        .unwrap();
    }
    assert!(load_or_create_secret(directory.path(), "bad.key").is_err());
}

#[test]
fn publishing_never_overwrites_an_existing_identity_or_leaves_temp_files() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("issuer.json");
    std::fs::write(&path, b"existing issuer").unwrap();
    let key = SigningKey::generate(&mut rand::rng());
    let candidate = StoredIdentity {
        version: 1,
        issuer_id: Uuid::new_v4(),
        secret_key: hex::encode(key.to_bytes()),
        public_key: hex::encode(key.verifying_key().to_bytes()),
    };
    assert!(persist_new_identity(&path, &candidate).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"existing issuer");
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
}
