use super::{
    Arc, CodeSender, Email, EmailAuth, Hmac, Pin, Sha256, generate_code, normalize_email,
    valid_code_shape,
};

#[test]
fn hmac_sha256_matches_rfc_4231_case_2_construction() {
    // Sanity check of the primitive itself with the RFC 4231 test case 2 vector.
    let mut mac = <Hmac<Sha256> as hmac::digest::KeyInit>::new_from_slice(b"Jefe").unwrap();
    mac.update(b"what do ya want for nothing?");
    assert_eq!(
        hex::encode(mac.finalize().into_bytes()),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
}

#[test]
fn mac_fields_are_domain_separated_and_unambiguous() {
    struct Nop;
    impl CodeSender for Nop {
        fn send<'a>(
            &'a self,
            _: &'a str,
            _: Email,
        ) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>> {
            Box::pin(async { Ok(()) })
        }
    }
    let auth = EmailAuth::new([7; 32], Arc::new(Nop));
    assert_ne!(auth.mac("a", &["bc"]), auth.mac("ab", &["c"]));
    assert_ne!(auth.mac("d", &["a", "bc"]), auth.mac("d", &["ab", "c"]));
    assert_ne!(auth.email_mac("x@y.zz"), auth.source_mac("x@y.zz"));
    let other = EmailAuth::new([8; 32], Arc::new(Nop));
    assert_ne!(auth.email_mac("x@y.zz"), other.email_mac("x@y.zz"));
}

#[test]
fn codes_are_eight_digits_and_vary() {
    let codes: std::collections::HashSet<String> = (0..64).map(|_| generate_code()).collect();
    assert!(codes.len() > 60);
    assert!(codes.iter().all(|code| valid_code_shape(code)));
}

#[test]
fn normalization_accepts_and_rejects_expected_shapes() {
    assert_eq!(
        normalize_email("  Person.Name+Tag@Example.COM \n").as_deref(),
        Some("person.name+tag@example.com")
    );
    for bad in [
        "",
        "plain",
        "a@b",
        "a@@b.cc",
        "a@b@c.cc",
        "@b.cc",
        "a b@c.cc",
        ".a@b.cc",
        "a.@b.cc",
        "a..b@c.cc",
        "\"a\"@b.cc",
        "a@b.c",
        "a@b.123",
        "a@[127.0.0.1]",
        "a@-b.cc",
        "a@b-.cc",
        "a@b..cc",
        "а@b.cc",
        "a@b.cc\r\nBcc: x@y.cc",
        "a<script>@b.cc",
    ] {
        assert!(normalize_email(bad).is_none(), "{bad:?}");
    }
    assert!(normalize_email(&format!("{}@b.cc", "a".repeat(65))).is_none());
    assert!(normalize_email(&format!("a@{}.cc", "b".repeat(64))).is_none());
    assert!(normalize_email(&format!("a@{}.cc", "b.".repeat(130))).is_none());
}
use hmac::Mac;
