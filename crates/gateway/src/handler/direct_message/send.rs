use anyhow::Result;
use tracing::warn;

use crate::{
    domain::session,
    net::state::{BroadcastMsg, State},
    proto::v5,
};

pub async fn handle_dm_message(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    msg: v5::SendDm,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;
    let my_id = sess.user_id.clone();
    drop(sess);

    // Rate limit check (token bucket per session).
    if !state.rate_limiter.try_consume(session_id) {
        state.metrics.inc(&state.metrics.rate_limited_events);
        warn!("rate-limited DM session {session_id}");
        outbound
            .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
                code: v5::ErrorCode::RateLimited as i32,
                message: "you are sending messages too quickly".into(),
                retry_after_ms: 0,
                protocol_min: 0,
                protocol_max: 0,
            }))
            .await?;
        return Ok(());
    }

    let other_id = state
        .storage
        .get_dm_user_id(&msg.dm_id, &my_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("user not in DM"))?;
    if state.storage.is_blocked(&other_id, &my_id).await? {
        outbound
            .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
                code: v5::ErrorCode::Forbidden as i32,
                message: "blocked".into(),
                retry_after_ms: 0,
                protocol_min: 0,
                protocol_max: 0,
            }))
            .await?;
        return Ok(());
    }

    let saved = state
        .storage
        .save_dm_message(&msg.dm_id, &my_id, &msg.content)
        .await?;
    state.metrics.inc(&state.metrics.dm_messages_sent);

    state
        .storage
        .increment_dm_unread(&msg.dm_id, &other_id)
        .await?;

    if let Some(recipient_sid) =
        session::get_session_id_by_user_id(&state.sessions, &other_id).await
    {
        let data = crate::net::outbound::ServerMessage::DmMessageEvent(v5::DmMessageEvent {
            dm_id: msg.dm_id.clone(),
            sender_id: my_id.clone(),
            content: msg.content.clone(),
            timestamp: saved.timestamp,
        });
        let _ = state.broadcast.send(BroadcastMsg {
            channel_id: None,
            exclude_session: None,
            target_session_id: Some(recipient_sid),
            data,
        });
    } else {
        warn!("dm recipient offline: {}", &other_id[..8]);
    }

    outbound
        .send(crate::net::outbound::ServerMessage::SendDmResult(
            v5::SendDmResult {
                dm_id: msg.dm_id,
                sender_id: my_id,
                content: msg.content,
                timestamp: saved.timestamp,
            },
        ))
        .await?;
    Ok(())
}
