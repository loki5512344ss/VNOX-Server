use prost::Message;
use vnox_gateway::proto::*;

#[test]
fn old_device_group_packet_ids_are_gone() {
    for raw in 0x0250u16..=0x0259 {
        assert_eq!(PacketId::from_u16(raw), None, "legacy id 0x{raw:04x}");
    }
    assert_eq!(PacketId::from_u16(3), Some(PacketId::Session));
    for raw in [
        0x0012, 0x0042, 0x0043, 0x00FF, 0x0180, 0x0181, 0x0200, 0x0201, 0x0202, 0x0203,
        0x0204, 0x0205, 0x0206, 0x0220, 0x0221, 0x0222, 0x0230, 0x0231, 0x0232, 0x0240,
        0x0241, 0x0242,
    ] {
        assert_eq!(
            PacketId::from_u16(raw),
            None,
            "migrated content id 0x{raw:04x}"
        );
    }
    for raw in 0x0100u16..=0x0113 {
        assert_eq!(
            PacketId::from_u16(raw),
            None,
            "migrated guild id 0x{raw:04x}"
        );
    }
    for raw in 0..=u16::MAX {
        if let Some(id) = PacketId::from_u16(raw) {
            assert_eq!(id as u16, raw);
        }
    }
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
