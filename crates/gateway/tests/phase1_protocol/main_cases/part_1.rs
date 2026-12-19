use prost::Message;
use vnox_gateway::proto::*;

#[test]
fn reserved_tag_15_is_unknown_in_both_v5_frames() {
    // request_id=7 plus field 15 length-delimited (key 15<<3|2 = 0x7a).
    let raw = [0x08, 0x07, 0x7a, 0x02, 0x08, 0x01];
    let client = v5::ClientFrame::decode(&raw[..]).unwrap();
    assert_eq!(client.request_id, 7);
    assert!(client.body.is_none());
    let server = v5::ServerFrame::decode(&raw[..]).unwrap();
    assert_eq!(server.request_id, 7);
    assert!(server.body.is_none());
}

#[test]
fn capability_fields_are_additive() {
    assert!(Session::decode(&[][..]).unwrap().capabilities.is_empty());
    assert_eq!(
        Session {
            capabilities: vec![v5::Capability::NodeSettings as i32],
            ..Default::default()
        }
        .encode_to_vec(),
        vec![42, 1, 2]
    );
    assert_eq!(
        v5::codes::known_capabilities(&[v5::Capability::Forums as i32, 99]),
        vec![v5::Capability::Forums]
    );
}

#[test]
fn phase1_error_mapping_matches_v5_table() {
    use v5::ErrorCode;
    for (old, expected) in [
        (0, ErrorCode::Unspecified),
        (1, ErrorCode::InvalidRequest),
        (2, ErrorCode::CapabilityRequired),
        (3, ErrorCode::AuthFailed),
        (4, ErrorCode::CapabilityRequired),
        (5, ErrorCode::Forbidden),
        (6, ErrorCode::NotFound),
        (7, ErrorCode::Conflict),
        (8, ErrorCode::Conflict),
        (9, ErrorCode::QuotaExceeded),
        (10, ErrorCode::RateLimited),
        (11, ErrorCode::Internal),
        (12, ErrorCode::NotSupported),
        (-1, ErrorCode::Internal),
        (13, ErrorCode::Internal),
    ] {
        assert_eq!(v5::codes::from_phase1(old), expected, "old code {old}");
    }
}
