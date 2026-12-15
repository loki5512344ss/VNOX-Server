use super::{LiveKitConfig, parse_config};

const BASE: &str = r#"
[node]
name = "n"
address = "127.0.0.1"
[gateway]
bind = "127.0.0.1:7600"
[voice]
bind = "127.0.0.1:7700"
[storage]
data_dir = "./dev/data"
"#;

fn livekit(section: &str) -> LiveKitConfig {
    toml::from_str(section).unwrap()
}

#[test]
fn livekit_is_disabled_by_default() {
    let config = parse_config(BASE).unwrap();
    assert!(!config.livekit.enabled);
    assert!(config.livekit.active().is_none());
}

#[test]
fn enabled_livekit_requires_url_key_and_secret() {
    let cfg = livekit("enabled = true");
    assert!(cfg.validate().is_err());
    let cfg = livekit("enabled = true\nurl = \"wss://[2001:db8::1]:7880\"");
    assert!(cfg.validate().is_err());
    let cfg = livekit(
        "enabled = true\nurl = \"wss://[2001:db8::1]:7880\"\napi_key = \"devkey\"",
    );
    assert!(cfg.validate().is_err());
}

#[test]
fn livekit_url_must_be_ws_or_wss() {
    let cfg = livekit(
        "enabled = true\nurl = \"http://example:7880\"\napi_key = \"k\"\napi_secret = \"0123456789abcdef\"",
    );
    assert!(cfg.validate().is_err());
}

#[test]
fn livekit_api_secret_must_be_long_enough() {
    let cfg = livekit(
        "enabled = true\nurl = \"wss://[2001:db8::1]:7880\"\napi_key = \"k\"\napi_secret = \"short\"",
    );
    assert!(cfg.validate().is_err());
}

#[test]
fn valid_livekit_section_is_accepted_and_active() {
    let text = format!(
        "{BASE}\n[livekit]\nurl = \"wss://203.0.113.10:7880\"\napi_key = \"devkey\"\napi_secret = \"0123456789abcdef0123456789abcdef\"\nenabled = true\n"
    );
    let config = parse_config(&text).unwrap();
    let (url, key, secret) = config.livekit.active().expect("active");
    assert_eq!(url, "wss://203.0.113.10:7880");
    assert_eq!(key, "devkey");
    assert_eq!(secret, "0123456789abcdef0123456789abcdef");
}

#[test]
fn disabled_livekit_section_never_activates_even_with_fields() {
    let cfg = livekit(
        "enabled = false\nurl = \"wss://[2001:db8::1]:7880\"\napi_key = \"k\"\napi_secret = \"0123456789abcdef\"",
    );
    assert!(cfg.validate().is_ok());
    assert!(cfg.active().is_none());
}

#[test]
fn enabled_livekit_with_missing_fields_fails_config_parsing() {
    let text = format!("{BASE}\n[livekit]\nenabled = true\nurl = \"wss://x:7880\"\n");
    assert!(parse_config(&text).is_err());
}
