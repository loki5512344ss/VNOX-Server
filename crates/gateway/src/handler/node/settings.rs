//! Public node settings and post-SESSION feature negotiation.
use crate::{
    domain::session,
    net::state::{BroadcastMsg, State},
    proto::{self, ClientFeatures, NodeSettingsRequest, NodeSettingsResult},
};
use anyhow::Result;
use prost::Message;

pub async fn features(sid: &str, payload: &[u8], state: &State) -> Result<()> {
    anyhow::ensure!(payload.len() <= 128, "client feature report is too large");
    let features = ClientFeatures::decode(payload)?;
    if let Some(session) = state.sessions.write().await.get_mut(sid) {
        session.client_features = features;
    }
    Ok(())
}

pub async fn handle(
    outbound: &mut impl crate::net::outbound::MessageSink,
    sid: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    let request = if payload.len() <= 12 * 1024 {
        NodeSettingsRequest::decode(payload).ok()
    } else {
        None
    };
    let Some(request) = request else {
        return send(
            outbound,
            NodeSettingsResult {
                error_code: proto::ErrorCode::InvalidPacket as u32,
                error: "invalid node settings request".into(),
                ..Default::default()
            },
        )
        .await;
    };
    let Some(session) = session::get(&state.sessions, sid).await else {
        return Ok(());
    };
    let mut result = NodeSettingsResult {
        request_id: request.request_id.clone(),
        ..Default::default()
    };
    let reject = if request.request_id.is_empty() || request.request_id.len() > 128 {
        Some((proto::ErrorCode::InvalidPacket, "request_id is required"))
    } else if !session
        .capabilities
        .contains(&crate::proto::v5::Capability::NodeSettings)
    {
        Some((
            proto::ErrorCode::InvalidPacket,
            "node settings capability was not negotiated",
        ))
    } else if request.update && !state.config.gateway.is_node_admin(&session.account_id) {
        Some((
            proto::ErrorCode::PermissionDenied,
            "node administrator account required",
        ))
    } else {
        None
    };
    if let Some((code, message)) = reject {
        result.error_code = code as u32;
        result.error = message.into();
        return send(outbound, result).await;
    }
    if request.update {
        let name = request.display_name.trim();
        let description = request.description.trim();
        if !valid_text(name, 100, false) || name.is_empty() || !valid_text(description, 2000, true)
        {
            result.error_code = proto::ErrorCode::InvalidPacket as u32;
            result.error="name must contain 1–100 characters; description maximum 2000 characters, without control characters".into();
            return send(outbound, result).await;
        }
        let guard = state.access.write().await;
        state.storage.save_node_settings(name, description).await?;
        *state.node_settings.write().await = (name.to_owned(), description.to_owned());
        let event = NodeSettingsResult {
            display_name: name.into(),
            description: description.into(),
            ..Default::default()
        };
        let recipients: Vec<_> = state
            .sessions
            .read()
            .await
            .values()
            .filter(|session| {
                session.session_id != sid
                    && session
                        .capabilities
                        .contains(&crate::proto::v5::Capability::NodeSettings)
            })
            .map(|session| session.session_id.clone())
            .collect();
        for recipient in recipients {
            let _ = state.broadcast.send(BroadcastMsg {
                channel_id: None,
                exclude_session: None,
                target_session_id: Some(recipient),
                data: crate::net::outbound::ServerMessage::NodeSettingsResult((event).clone()),
            });
        }
        drop(guard);
    }
    let current = state.node_settings.read().await;
    result.display_name = current.0.clone();
    result.description = current.1.clone();
    drop(current);
    send(outbound, result).await
}
fn valid_text(value: &str, max: usize, multiline: bool) -> bool {
    value.chars().count()<=max && !value.chars().any(|c|(c.is_control() && !(multiline && matches!(c,'\n'|'\t'))) || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
async fn send(
    outbound: &mut impl crate::net::outbound::MessageSink,
    result: NodeSettingsResult,
) -> Result<()> {
    outbound
        .send(crate::net::outbound::ServerMessage::NodeSettingsResult(
            (result).clone(),
        ))
        .await
}
