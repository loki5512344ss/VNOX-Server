use anyhow::Result;

use crate::{
    domain::session,
    handler::social::wire,
    net::state::{BroadcastMsg, State},
    proto::v5,
};

pub async fn handle_presence_update(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::UpdatePresence,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    let status = wire::update_status(req.status);
    let status_db = wire::status_to_db(status as i32);
    let activity = wire::activity_from_value(req.activity_type);
    let activity_db = wire::activity_to_db(activity as i32);

    let info = v5::PresenceInfo {
        user_id: sess.user_id.clone(),
        nickname: sess.nickname.clone(),
        status: status as i32,
        activity_type: activity as i32,
        activity_text: req.activity_text,
    };

    state
        .presences
        .write()
        .await
        .insert(sess.user_id.clone(), info.clone());

    if let Err(e) = state
        .storage
        .save_presence(
            &sess.user_id,
            &sess.nickname,
            status_db,
            activity_db,
            info.activity_text.as_deref(),
        )
        .await
    {
        tracing::warn!("failed to save presence: {e}");
    }

    let event = v5::PresenceEvent {
        user_id: info.user_id,
        nickname: info.nickname,
        status: info.status,
        activity_type: info.activity_type,
        activity_text: info.activity_text,
    };

    let _ = state.broadcast.send(BroadcastMsg {
        channel_id: None,
        exclude_session: Some(session_id.into()),
        target_session_id: None,
        data: crate::net::outbound::ServerMessage::PresenceEvent(event),
    });

    outbound
        .send(crate::net::outbound::ServerMessage::UpdatePresenceResult(
            v5::UpdatePresenceResult {},
        ))
        .await?;
    Ok(())
}

pub async fn handle_presence_sync(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    state: &State,
) -> Result<()> {
    let _sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    let presences: Vec<v5::PresenceInfo> = state.presences.read().await.values().cloned().collect();

    outbound
        .send(crate::net::outbound::ServerMessage::SyncPresenceResult(
            v5::SyncPresenceResult { presences },
        ))
        .await?;
    Ok(())
}
