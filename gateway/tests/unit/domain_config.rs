
use super::{GatewayConfig};

fn gateway(extra: &str) -> GatewayConfig {
    toml::from_str(&format!("bind = \"127.0.0.1:0\"\n{extra}")).unwrap()
}

#[test]
fn node_admin_allowlist_accepts_only_explicit_non_nil_account_uuids() {
    let none = gateway("");
    none.validate_admin_accounts().unwrap();
    assert!(!none.is_node_admin("nick"));
    for invalid in [
        "nickname".to_owned(),
        "a".repeat(64),
        uuid::Uuid::nil().to_string(),
    ] {
        assert!(
            gateway(&format!("admin_account_ids = [\"{invalid}\"]"))
                .validate_admin_accounts()
                .is_err()
        );
    }
    let account = uuid::Uuid::new_v4();
    let valid = gateway(&format!("admin_account_ids = [\"{account}\"]"));
    valid.validate_admin_accounts().unwrap();
    assert!(valid.is_node_admin(&account.to_string()));
    assert!(!valid.is_node_admin(&uuid::Uuid::new_v4().to_string()));
    assert!(
        gateway(&format!(
            "admin_account_ids = [\"{account}\",\"{account}\"]"
        ))
        .validate_admin_accounts()
        .is_err()
    );
}
#[test]
fn tls_defaults_to_generated_certificate() {
    gateway("").validate_tls().unwrap();
}

#[test]
fn plaintext_opt_out_is_a_startup_error() {
    let error = gateway("tls_enabled = false").validate_tls().unwrap_err();
    assert!(error.to_string().contains("TLS 1.3"));
    gateway("tls_enabled = true").validate_tls().unwrap();
}

#[test]
fn certificate_and_key_must_be_configured_together() {
    assert!(gateway("tls_cert_path = \"c.pem\"").validate_tls().is_err());
    assert!(gateway("tls_key_path = \"k.pem\"").validate_tls().is_err());
    gateway("tls_cert_path = \"c.pem\"\ntls_key_path = \"k.pem\"")
        .validate_tls()
        .unwrap();
}
