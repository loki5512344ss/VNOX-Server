use anyhow::Result;

use crate::{
    domain::session,
    net::state::State,
    proto::v5,
};

pub async fn handle_dm_start(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::StartDm,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;
    let my_id = sess.user_id.clone();
    drop(sess);

    if state
        .storage
        .is_blocked(&req.target_user_id, &my_id)
        .await?
    {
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

    if req.target_user_id == my_id {
        outbound
            .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
                code: v5::ErrorCode::InvalidRequest as i32,
                message: "cannot DM yourself".into(),
                retry_after_ms: 0,
                protocol_min: 0,
                protocol_max: 0,
            }))
            .await?;
        return Ok(());
    }

    let (dm_id, unread_count) = state
        .storage
        .find_or_create_dm(&my_id, &req.target_user_id)
        .await?;
    let other_id = state
        .storage
        .get_dm_user_id(&dm_id, &my_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("user not in DM"))?;
    let other_account_id = state
        .storage
        .get_dm_account_id(&other_id)
        .await?
        .unwrap_or_default();
    let nickname = state
        .storage
        .get_dm_nickname(&other_id)
        .await?
        .unwrap_or_else(|| other_id[..8].to_string());
    let messages = state
        .storage
        .get_dm_messages(&dm_id, 50, None, None)
        .await?;

    let resp = v5::StartDmResult {
        dm_id,
        other_user_id: other_id,
        other_nickname: nickname,
        messages,
        unread_count: unread_count as u32,
        other_account_id,
    };
    outbound
        .send(crate::net::outbound::ServerMessage::StartDmResult(resp))
        .await?;
    Ok(())
}

pub async fn handle_dm_read_ack(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::AckDmRead,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;
    let my_id = sess.user_id.clone();
    drop(sess);

    state.storage.reset_dm_unread(&req.dm_id, &my_id).await?;

    outbound
        .send(crate::net::outbound::ServerMessage::AckDmReadResult(
            v5::AckDmReadResult {},
        ))
        .await?;
    Ok(())
}
