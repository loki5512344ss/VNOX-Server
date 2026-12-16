use anyhow::Result;

use crate::{domain::session, proto::v5};

pub async fn handle_friend_decline(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::DeclineFriend,
    state: &crate::net::state::State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    state
        .storage
        .decline_friend_request(&req.from_user_id, &sess.user_id)
        .await?;

    outbound
        .send(crate::net::outbound::ServerMessage::DeclineFriendResult(
            v5::DeclineFriendResult {},
        ))
        .await?;
    Ok(())
}
