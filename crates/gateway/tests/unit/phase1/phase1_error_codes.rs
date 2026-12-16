use prost::Message;
use vnox_gateway::proto::{Phase1Error, Phase1ErrorCode};

#[test]
fn phase1_error_names_keep_original_numeric_wire_codes() {
    use Phase1ErrorCode as Code;
    let variants = [
        Code::Unspecified,
        Code::InvalidRequest,
        Code::CapabilityRequired,
        Code::Unauthorized,
        Code::DeviceRequired,
        Code::Forbidden,
        Code::NotFound,
        Code::Conflict,
        Code::PrekeyExhausted,
        Code::QuotaExceeded,
        Code::RateLimited,
        Code::Internal,
        Code::NotSupported,
    ];
    for (number, name, wire) in [
        (0, "PHASE1_ERROR_CODE_UNSPECIFIED", &[][..]),
        (1, "PHASE1_ERROR_CODE_INVALID_REQUEST", &[8, 1][..]),
        (2, "PHASE1_ERROR_CODE_CAPABILITY_REQUIRED", &[8, 2][..]),
        (3, "PHASE1_ERROR_CODE_UNAUTHORIZED", &[8, 3][..]),
        (4, "PHASE1_ERROR_CODE_DEVICE_REQUIRED", &[8, 4][..]),
        (5, "PHASE1_ERROR_CODE_FORBIDDEN", &[8, 5][..]),
        (6, "PHASE1_ERROR_CODE_NOT_FOUND", &[8, 6][..]),
        (7, "PHASE1_ERROR_CODE_CONFLICT", &[8, 7][..]),
        (8, "PHASE1_ERROR_CODE_PREKEY_EXHAUSTED", &[8, 8][..]),
        (9, "PHASE1_ERROR_CODE_QUOTA_EXCEEDED", &[8, 9][..]),
        (10, "PHASE1_ERROR_CODE_RATE_LIMITED", &[8, 10][..]),
        (11, "PHASE1_ERROR_CODE_INTERNAL", &[8, 11][..]),
        (12, "PHASE1_ERROR_CODE_NOT_SUPPORTED", &[8, 12][..]),
    ] {
        let variant = Phase1ErrorCode::try_from(number).unwrap();
        assert_eq!(variants[usize::try_from(number).unwrap()], variant);
        assert_eq!(variant.as_str_name(), name);
        assert_eq!(Phase1ErrorCode::from_str_name(name), Some(variant));
        let error = Phase1Error {
            code: number,
            message: String::new(),
        };
        assert_eq!(error.encode_to_vec(), wire);
        assert_eq!(Phase1Error::decode(wire).unwrap(), error);
    }
    assert!(Phase1ErrorCode::try_from(13).is_err());
    assert!(Phase1ErrorCode::from_str_name("PHASE1_ERROR_INVALID_REQUEST").is_none());
}
