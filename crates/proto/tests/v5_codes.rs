//! Error and capability rules from the LNEx v5 specification.
use vnox_proto::ErrorCode as V4Code;
use vnox_proto::v5::codes::{
    Capability, ErrorCode, error_code_or_internal, from_phase1, from_v4, negotiate,
};

#[test]
fn every_error_code_round_trips_through_its_number() {
    for code in [
        ErrorCode::Unspecified,
        ErrorCode::InvalidRequest,
        ErrorCode::UnsupportedVersion,
        ErrorCode::AuthFailed,
        ErrorCode::SessionExpired,
        ErrorCode::Forbidden,
        ErrorCode::NotFound,
        ErrorCode::Conflict,
        ErrorCode::RateLimited,
        ErrorCode::QuotaExceeded,
        ErrorCode::PayloadTooLarge,
        ErrorCode::NotSupported,
        ErrorCode::CapabilityRequired,
        ErrorCode::Unavailable,
        ErrorCode::Internal,
    ] {
        assert_eq!(error_code_or_internal(code as i32), code);
    }
}

#[test]
fn numbers_match_the_specification() {
    assert_eq!(ErrorCode::InvalidRequest as i32, 1);
    assert_eq!(ErrorCode::UnsupportedVersion as i32, 2);
    assert_eq!(ErrorCode::AuthFailed as i32, 3);
    assert_eq!(ErrorCode::Forbidden as i32, 5);
    assert_eq!(ErrorCode::NotSupported as i32, 11);
    assert_eq!(ErrorCode::CapabilityRequired as i32, 12);
    assert_eq!(ErrorCode::Internal as i32, 14);
}

#[test]
fn unknown_code_is_treated_as_internal() {
    assert_eq!(error_code_or_internal(15), ErrorCode::Internal);
    assert_eq!(error_code_or_internal(-3), ErrorCode::Internal);
    assert_eq!(error_code_or_internal(9999), ErrorCode::Internal);
}

#[test]
fn v4_codes_map_as_documented() {
    assert_eq!(
        from_v4(V4Code::VersionMismatch),
        ErrorCode::UnsupportedVersion
    );
    assert_eq!(from_v4(V4Code::AuthFailed), ErrorCode::AuthFailed);
    assert_eq!(from_v4(V4Code::SessionExpired), ErrorCode::SessionExpired);
    assert_eq!(from_v4(V4Code::PermissionDenied), ErrorCode::Forbidden);
    assert_eq!(from_v4(V4Code::ChannelNotFound), ErrorCode::NotFound);
    assert_eq!(from_v4(V4Code::GuildNotFound), ErrorCode::NotFound);
    assert_eq!(from_v4(V4Code::RateLimited), ErrorCode::RateLimited);
    assert_eq!(from_v4(V4Code::InvalidPacket), ErrorCode::InvalidRequest);
    assert_eq!(from_v4(V4Code::NodeUnavailable), ErrorCode::Unavailable);
    assert_eq!(from_v4(V4Code::Blocked), ErrorCode::Forbidden);
    assert_eq!(from_v4(V4Code::Internal), ErrorCode::Internal);
}

#[test]
fn phase1_codes_map_as_documented() {
    let table = [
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
    ];
    for (old, new) in table {
        assert_eq!(from_phase1(old), new, "phase1 code {old}");
    }
    assert_eq!(from_phase1(13), ErrorCode::Internal);
}

#[test]
fn negotiation_returns_the_intersection_in_ascending_order() {
    let offered = [Capability::Forums as i32, Capability::LiveProfiles as i32];
    let wanted = [
        Capability::Forums as i32,
        Capability::LivekitVoice as i32,
        Capability::LiveProfiles as i32,
    ];
    assert_eq!(
        negotiate(&offered, &wanted),
        vec![Capability::LiveProfiles, Capability::Forums]
    );
}

#[test]
fn negotiation_ignores_unknown_and_unspecified_values() {
    let offered = [Capability::Forums as i32, 4242, 0];
    let wanted = [4242, 0, Capability::Forums as i32];
    assert_eq!(negotiate(&offered, &wanted), vec![Capability::Forums]);
}

#[test]
fn negotiation_has_no_duplicates() {
    let offered = [Capability::Forums as i32, Capability::Forums as i32];
    let wanted = [Capability::Forums as i32];
    assert_eq!(negotiate(&offered, &wanted), vec![Capability::Forums]);
}
