use anyhow::Result;
use prost::Message;

use crate::{
    domain::session,
    net::state::State,
    proto::{
        BlockListPayload, BlockUserPayload, FriendRemovePayload, SimpleResponsePayload,
        UnblockUserPayload,
    },
};

pub async fn handle_friend_remove(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    let req = FriendRemovePayload::decode(payload)?;
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    state
        .storage
        .remove_friend(&sess.user_id, &req.user_id)
        .await?;

    outbound
        .send(crate::net::outbound::ServerMessage::FriendRemove(
            SimpleResponsePayload {
                ok: true,
                user_id: None,
                role_id: None,
            },
        ))
        .await?;
    Ok(())
}

pub async fn handle_block_user(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    let req = BlockUserPayload::decode(payload)?;
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    state
        .storage
        .block_user(&sess.user_id, &req.user_id)
        .await?;

    outbound
        .send(crate::net::outbound::ServerMessage::BlockUser(
            SimpleResponsePayload {
                ok: true,
                user_id: None,
                role_id: None,
            },
        ))
        .await?;
    Ok(())
}

pub async fn handle_unblock_user(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    let req = UnblockUserPayload::decode(payload)?;
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    state
        .storage
        .unblock_user(&sess.user_id, &req.user_id)
        .await?;

    outbound
        .send(crate::net::outbound::ServerMessage::UnblockUser(
            SimpleResponsePayload {
                ok: true,
                user_id: None,
                role_id: None,
            },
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
        .send(crate::net::outbound::ServerMessage::BlockList(
            BlockListPayload { blocked },
        ))
        .await?;
    Ok(())
}
