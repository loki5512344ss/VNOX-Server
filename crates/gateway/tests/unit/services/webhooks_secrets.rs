use super::{open, seal, verify};

#[test]
fn github_reference_signature_and_tampering() {
    let key = "It's a Secret to Everybody";
    let body = b"Hello, World!";
    let signature = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";
    assert!(verify(key, body, signature));
    assert!(!verify(key, b"changed", signature));
}
#[test]
fn protected_secret_is_bound_to_hook_identity() {
    let blob = seal(&[7; 32], "first", "secret").unwrap();
    assert_eq!(open(&[7; 32], "first", &blob).unwrap(), "secret");
    assert!(open(&[7; 32], "second", &blob).is_err());
    assert!(open(&[8; 32], "first", &blob).is_err());
}
