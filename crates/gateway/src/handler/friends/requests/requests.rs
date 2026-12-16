use anyhow::Result;

use crate::{
    domain::session,
    net::state::State,
    proto::v5::{self, FriendEventType},
};

use super::send_err;

pub async fn handle_friend_request(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::RequestFriend,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    if state
        .storage
        .is_blocked(&req.to_user_id, &sess.user_id)
        .await?
    {
        send_err(
            outbound,
            crate::proto::ErrorCode::Blocked,
            "you are blocked by this user",
        )
        .await?;
        return Ok(());
    }

    if state
        .storage
        .is_friend(&sess.user_id, &req.to_user_id)
        .await?
    {
        send_err(
            outbound,
            crate::proto::ErrorCode::InvalidPacket,
            "already friends",
        )
        .await?;
        return Ok(());
    }

    let ok = state
        .storage
        .create_friend_request(&sess.user_id, &req.to_user_id)
        .await?;
    if !ok {
        send_err(
            outbound,
            crate::proto::ErrorCode::InvalidPacket,
            "already friends or request pending",
        )
        .await?;
        return Ok(());
    }

    let ev = v5::FriendEvent {
        event: FriendEventType::RequestReceived as i32,
        user_id: sess.user_id.clone(),
        nickname: Some(sess.nickname.clone()),
    };
    super::notify_user(state, &req.to_user_id, &ev).await;

    outbound
        .send(crate::net::outbound::ServerMessage::RequestFriendResult(
            v5::RequestFriendResult {
                to_user_id: req.to_user_id,
            },
        ))
        .await?;
    Ok(())
}

pub async fn handle_friend_accept(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::AcceptFriend,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    let ok = state
        .storage
        .accept_friend_request(&req.from_user_id, &sess.user_id)
        .await?;
    if !ok {
        send_err(
            outbound,
            crate::proto::ErrorCode::InvalidPacket,
            "no pending request",
        )
        .await?;
        return Ok(());
    }

    let ev = v5::FriendEvent {
        event: FriendEventType::RequestAccepted as i32,
        user_id: sess.user_id.clone(),
        nickname: Some(sess.nickname.clone()),
    };
    super::notify_user(state, &req.from_user_id, &ev).await;

    outbound
        .send(crate::net::outbound::ServerMessage::AcceptFriendResult(
            v5::AcceptFriendResult {
                from_user_id: req.from_user_id,
            },
        ))
        .await?;
    Ok(())
}
