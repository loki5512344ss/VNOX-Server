use prost::Message;
use vnox_gateway::proto::*;

#[test]
fn old_device_group_packet_ids_are_gone() {
    for raw in 0x0250u16..=0x0259 {
        assert_eq!(PacketId::from_u16(raw), None, "legacy id 0x{raw:04x}");
    }
    assert_eq!(PacketId::from_u16(3), Some(PacketId::Session));
    assert_eq!(PacketId::from_u16(0x232), Some(PacketId::ClientFeatures));
    for raw in 0..=u16::MAX {
        if let Some(id) = PacketId::from_u16(raw) {
            assert_eq!(id as u16, raw);
        }
    }
}

#[test]
fn capability_fields_are_additive() {
    assert!(!Session::decode(&[][..]).unwrap().lnex_phase1);
    assert!(!ClientFeatures::decode(&[][..]).unwrap().lnex_phase1);
    assert_eq!(
        Session {
            lnex_phase1: true,
            ..Default::default()
        }
        .encode_to_vec(),
        vec![72, 1]
    );
    assert_eq!(
        ClientFeatures {
            lnex_phase1: true,
            ..Default::default()
        }
        .encode_to_vec(),
        vec![32, 1]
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
