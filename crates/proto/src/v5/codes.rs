//! Error codes and capabilities: the single vocabulary shared by every v5 message.

pub use super::{Capability, ErrorCode};
use crate::ErrorCode as V4Code;

/// Decode a wire error code; an unknown value is treated as `INTERNAL`.
pub fn error_code_or_internal(value: i32) -> ErrorCode {
    ErrorCode::try_from(value).unwrap_or(ErrorCode::Internal)
}

/// Map a v4 gateway error code to its v5 name.
pub fn from_v4(code: V4Code) -> ErrorCode {
    match code {
        V4Code::VersionMismatch => ErrorCode::UnsupportedVersion,
        V4Code::AuthFailed => ErrorCode::AuthFailed,
        V4Code::SessionExpired => ErrorCode::SessionExpired,
        V4Code::PermissionDenied | V4Code::Blocked => ErrorCode::Forbidden,
        V4Code::ChannelNotFound | V4Code::GuildNotFound => ErrorCode::NotFound,
        V4Code::RateLimited => ErrorCode::RateLimited,
        V4Code::InvalidPacket => ErrorCode::InvalidRequest,
        V4Code::NodeUnavailable => ErrorCode::Unavailable,
        V4Code::Internal => ErrorCode::Internal,
    }
}

/// Map a `Phase1ErrorCode` number to its v5 name; unknown numbers become `INTERNAL`.
pub fn from_phase1(value: i32) -> ErrorCode {
    match value {
        0 => ErrorCode::Unspecified,
        1 => ErrorCode::InvalidRequest,
        2 | 4 => ErrorCode::CapabilityRequired,
        3 => ErrorCode::AuthFailed,
        5 => ErrorCode::Forbidden,
        6 => ErrorCode::NotFound,
        7 | 8 => ErrorCode::Conflict,
        9 => ErrorCode::QuotaExceeded,
        10 => ErrorCode::RateLimited,
        12 => ErrorCode::NotSupported,
        _ => ErrorCode::Internal,
    }
}

/// Capabilities present in both lists, ascending, without duplicates. Unknown and
/// unspecified values are ignored and never echoed.
pub fn negotiate(offered: &[i32], wanted: &[i32]) -> Vec<Capability> {
    let known = |list: &[i32]| -> Vec<Capability> {
        list.iter()
            .filter_map(|v| Capability::try_from(*v).ok())
            .filter(|c| *c != Capability::Unspecified)
            .collect()
    };
    let offered = known(offered);
    let mut agreed: Vec<Capability> = known(wanted)
        .into_iter()
        .filter(|c| offered.contains(c))
        .collect();
    agreed.sort_by_key(|c| *c as i32);
    agreed.dedup();
    agreed
}
