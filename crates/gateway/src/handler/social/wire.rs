//! Thin conversion between LNEx v5 social typed values and stored presence strings.
use crate::proto::v5::{PresenceActivityType, PresenceStatus};

pub(crate) fn status_from_value(value: i32) -> PresenceStatus {
    PresenceStatus::try_from(value).unwrap_or(PresenceStatus::Unspecified)
}

pub(crate) fn status_from_db(value: &str) -> PresenceStatus {
    match value {
        "ONLINE" => PresenceStatus::Online,
        "IDLE" => PresenceStatus::Idle,
        "DO_NOT_DISTURB" => PresenceStatus::DoNotDisturb,
        "OFFLINE" => PresenceStatus::Offline,
        "INVISIBLE" => PresenceStatus::Invisible,
        _ => PresenceStatus::Unspecified,
    }
}

pub(crate) fn update_status(value: i32) -> PresenceStatus {
    match status_from_value(value) {
        PresenceStatus::Unspecified => PresenceStatus::Online,
        status => status,
    }
}

pub(crate) fn status_to_db(value: i32) -> &'static str {
    match status_from_value(value) {
        PresenceStatus::Online | PresenceStatus::Unspecified => "ONLINE",
        PresenceStatus::Idle => "IDLE",
        PresenceStatus::DoNotDisturb => "DO_NOT_DISTURB",
        PresenceStatus::Offline => "OFFLINE",
        PresenceStatus::Invisible => "INVISIBLE",
    }
}

pub(crate) fn activity_from_value(value: i32) -> PresenceActivityType {
    PresenceActivityType::try_from(value).unwrap_or(PresenceActivityType::Unspecified)
}

pub(crate) fn activity_from_db(value: Option<&str>) -> PresenceActivityType {
    match value {
        Some("PLAYING") => PresenceActivityType::Playing,
        Some("LISTENING") => PresenceActivityType::Listening,
        Some("WATCHING") => PresenceActivityType::Watching,
        Some("STREAMING") => PresenceActivityType::Streaming,
        Some("CUSTOM") => PresenceActivityType::Custom,
        _ => PresenceActivityType::Unspecified,
    }
}

pub(crate) fn activity_to_db(value: i32) -> Option<&'static str> {
    match activity_from_value(value) {
        PresenceActivityType::Playing => Some("PLAYING"),
        PresenceActivityType::Listening => Some("LISTENING"),
        PresenceActivityType::Watching => Some("WATCHING"),
        PresenceActivityType::Streaming => Some("STREAMING"),
        PresenceActivityType::Custom => Some("CUSTOM"),
        PresenceActivityType::Unspecified => None,
    }
}
