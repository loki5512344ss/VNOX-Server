use super::{address, text};

#[test]
fn normalizes_addresses_and_rejects_unsafe_inputs() {
    assert_eq!(
        address("VOICE.Example.COM.:07600"),
        Some("voice.example.com:7600".into())
    );
    assert_eq!(address("8.8.8.8:7600"), Some("8.8.8.8:7600".into()));
    assert_eq!(address("[::ffff:8.8.8.8]:7600"), address("8.8.8.8:7600"));
    for bad in [
        "127.0.0.1:7600",
        "10.1.1.1:7600",
        "[::1]:7600",
        "[::ffff:127.0.0.1]:7600",
        "voice.local:7600",
        "foo:7600",
        "foo.com:0",
        "foo.com:65536",
        "https://foo.com:7600",
        "x@foo.com:7600",
        "foo.com/path:7600",
        "foo.com:7600\n",
        "1.2.3.999:7600",
    ] {
        assert_eq!(address(bad), None, "{bad}");
    }
    assert_eq!(text("line\nbreak", 80, false), None);
    assert_eq!(text(&"x".repeat(81), 80, false), None);
}
