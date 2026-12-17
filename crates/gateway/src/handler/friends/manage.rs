use anyhow::Result;

use crate::{domain::session, net::state::State, proto::v5};

pub async fn handle_friend_remove(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::RemoveFriend,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    state
        .storage
        .remove_friend(&sess.user_id, &req.user_id)
        .await?;

    outbound
        .send(crate::net::outbound::ServerMessage::RemoveFriendResult(
            v5::RemoveFriendResult {},
        ))
        .await?;
    Ok(())
}

pub async fn handle_block_user(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::BlockUser,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    state
        .storage
        .block_user(&sess.user_id, &req.user_id)
        .await?;

    outbound
        .send(crate::net::outbound::ServerMessage::BlockUserResult(
            v5::BlockUserResult {},
        ))
        .await?;
    Ok(())
}

pub async fn handle_unblock_user(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::UnblockUser,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    state
        .storage
        .unblock_user(&sess.user_id, &req.user_id)
        .await?;

    outbound
        .send(crate::net::outbound::ServerMessage::UnblockUserResult(
            v5::UnblockUserResult {},
        ))
        .await?;
    Ok(())
}

pub async fn handle_block_list(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    let blocked = state.storage.list_blocks(&sess.user_id).await?;

    outbound
        .send(crate::net::outbound::ServerMessage::ListBlocksResult(
            v5::ListBlocksResult { blocked },
        ))
        .await?;
    Ok(())
}
