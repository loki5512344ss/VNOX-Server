use super::{endpoint, public_ip};

#[test]
fn denies_internal_special_and_mapped_addresses() {
    for value in [
        "127.0.0.1",
        "10.1.2.3",
        "169.254.169.254",
        "100.64.0.1",
        "192.0.0.1",
        "198.18.0.1",
        "224.0.0.1",
        "::1",
        "::ffff:127.0.0.1",
        "fe80::1",
        "fc00::1",
        "2001:db8::1",
        "2002:a00:1::1",
        "3fff::1",
    ] {
        assert!(!public_ip(value.parse().unwrap()), "{value}");
    }
    for value in ["8.8.8.8", "1.1.1.1", "2606:4700:4700::1111"] {
        assert!(public_ip(value.parse().unwrap()))
    }
}
#[test]
fn urls_require_clean_https_origin_and_path() {
    for value in [
        "http://example.org",
        "https://user:pass@example.org",
        "https://example.org/?token=x",
        "https://127.0.0.1",
        "file:///etc/passwd",
    ] {
        assert!(endpoint(value).is_err());
    }
    assert!(endpoint("https://example.org/events").is_ok());
}
