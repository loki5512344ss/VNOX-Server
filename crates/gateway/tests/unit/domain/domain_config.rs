use super::{GatewayConfig, parse_config};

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

#[test]
fn unknown_config_fields_name_the_field_and_section() {
    let base = r#"
        [node]
        name = "test"
        address = "127.0.0.1"

        [gateway]
        bind = "127.0.0.1:7600"

        [voice]
        bind = "127.0.0.1:7700"

        [storage]
        data_dir = "./data"
    "#;
    let cases = [
        ("root", format!("root_typo = true\n{base}"), "root_typo"),
        (
            "node",
            with_section_field(base, "node", "node_typo = true"),
            "node_typo",
        ),
        (
            "gateway",
            with_section_field(base, "gateway", "gateway_typo = true"),
            "gateway_typo",
        ),
        (
            "voice",
            with_section_field(base, "voice", "voice_typo = true"),
            "voice_typo",
        ),
        (
            "storage",
            with_section_field(base, "storage", "storage_typo = true"),
            "storage_typo",
        ),
        (
            "server",
            format!("{base}\n[server]\nserver_typo = true\n"),
            "server_typo",
        ),
        (
            "federation",
            format!("{base}\n[federation]\nenabled = false\nfederation_typo = true\n"),
            "federation_typo",
        ),
        (
            "gateway",
            format!(
                "{base}\n[gateway.central_account]\nissuer = \"issuer\"\n\
                 public_key = \"key\"\ncentral_typo = true\n"
            ),
            "central_typo",
        ),
    ];

    for (section, text, field) in cases {
        let error = parse_config(&text).unwrap_err().to_string();
        assert!(
            error.contains(section),
            "missing section `{section}` in {error}"
        );
        assert!(error.contains(field), "missing field `{field}` in {error}");
    }
}

#[test]
fn checked_in_config_examples_parse() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dev_config = std::fs::read_to_string(root.join("dev/config.toml")).unwrap();
    parse_config(&dev_config).unwrap();

    let dev_readme = std::fs::read_to_string(root.join("dev/README.md")).unwrap();
    parse_config(toml_block(&dev_readme).unwrap()).unwrap();

    let config_docs =
        std::fs::read_to_string(root.join("docs/03-server/configuration.md")).unwrap();
    parse_config(toml_block(&config_docs).unwrap()).unwrap();
}

fn with_section_field(document: &str, section: &str, field: &str) -> String {
    let header = format!("[{section}]");
    let position = document.find(&header).unwrap() + header.len();
    format!(
        "{}\n{field}\n{}",
        &document[..position],
        document[position..].trim()
    )
}

fn toml_block(document: &str) -> Option<&str> {
    document.split("```toml").nth(1)?.split("```").next()
}
