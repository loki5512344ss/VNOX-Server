//! Public node settings and feature negotiation through the v5 handshake capabilities.
use crate::{
    domain::session,
    net::state::{BroadcastMsg, State},
    proto::v5::{
        self, Capability, ErrorCode, NodeSettingsUpdatedEvent, UpdateNodeSettings,
        UpdateNodeSettingsResult,
    },
};
use anyhow::Result;
use prost::Message;

fn error(code: ErrorCode, message: &str) -> v5::Error {
    v5::Error {
        code: code as i32,
        message: message.chars().take(256).collect(),
        retry_after_ms: 0,
        protocol_min: 0,
        protocol_max: 0,
    }
}

pub async fn handle(
    outbound: &mut impl crate::net::outbound::MessageSink,
    sid: &str,
    request: UpdateNodeSettings,
    state: &State,
) -> Result<()> {
    if request.encoded_len() > 12 * 1024 {
        return outbound
            .send(crate::net::outbound::ServerMessage::ErrorV5(error(
                ErrorCode::InvalidRequest,
                "invalid node settings request",
            )))
            .await;
    }
    let Some(session) = session::get(&state.sessions, sid).await else {
        return outbound
            .send(crate::net::outbound::ServerMessage::ErrorV5(error(
                ErrorCode::SessionExpired,
                "session not found",
            )))
            .await;
    };
    let reject = if !session.capabilities.contains(&Capability::NodeSettings) {
        Some((
            ErrorCode::CapabilityRequired,
            "node settings capability was not negotiated",
        ))
    } else if request.update && !state.config.gateway.is_node_admin(&session.account_id) {
        Some((ErrorCode::Forbidden, "node administrator account required"))
    } else {
        None
    };
    if let Some((code, message)) = reject {
        return outbound
            .send(crate::net::outbound::ServerMessage::ErrorV5(error(
                code, message,
            )))
            .await;
    }
    let mut result = UpdateNodeSettingsResult::default();
    if request.update {
        let name = request.display_name.trim();
        let description = request.description.trim();
        if !valid_text(name, 100, false) || name.is_empty() || !valid_text(description, 2000, true)
        {
            return outbound
                .send(crate::net::outbound::ServerMessage::ErrorV5(error(
                    ErrorCode::InvalidRequest,
                    "name must contain 1–100 characters; description maximum 2000 characters, without control characters",
                )))
                .await;
        }
        let guard = state.access.write().await;
        state.storage.save_node_settings(name, description).await?;
        *state.node_settings.write().await = (name.to_owned(), description.to_owned());
        let event = NodeSettingsUpdatedEvent {
            display_name: name.into(),
            description: description.into(),
        };
        let recipients: Vec<_> = state
            .sessions
            .read()
            .await
            .values()
            .filter(|session| {
                session.session_id != sid
                    && session.capabilities.contains(&Capability::NodeSettings)
            })
            .map(|session| session.session_id.clone())
            .collect();
        for recipient in recipients {
            let _ = state.broadcast.send(BroadcastMsg {
                channel_id: None,
                exclude_session: None,
                target_session_id: Some(recipient),
                data: crate::net::outbound::ServerMessage::NodeSettingsUpdatedEvent(event.clone()),
            });
        }
        drop(guard);
    }
    let current = state.node_settings.read().await;
    result.display_name = current.0.clone();
    result.description = current.1.clone();
    drop(current);
    outbound
        .send(crate::net::outbound::ServerMessage::UpdateNodeSettingsResult(result))
        .await
}
fn valid_text(value: &str, max: usize, multiline: bool) -> bool {
    value.chars().count() <= max
        && !value.chars().any(|c| {
            (c.is_control() && !(multiline && matches!(c, '\n' | '\t')))
                || matches!(
                    c,
                    '\u{061c}'
                        | '\u{200e}'
                        | '\u{200f}'
                        | '\u{202a}'..='\u{202e}'
                        | '\u{2066}'..='\u{2069}'
                )
        })
}
