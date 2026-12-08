use anyhow::Result;
use prost::Message;

use crate::{
    domain::session,
    proto::{FriendDeclinePayload, SimpleResponsePayload},
};

pub async fn handle_friend_decline(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    payload: &[u8],
    state: &crate::net::state::State,
) -> Result<()> {
    let req = FriendDeclinePayload::decode(payload)?;
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    state
        .storage
        .decline_friend_request(&req.from_user_id, &sess.user_id)
        .await?;

    outbound
        .send(crate::net::outbound::ServerMessage::FriendDecline(
            SimpleResponsePayload {
                ok: true,
                user_id: None,
                role_id: None,
            },
        ))
        .await?;
    Ok(())
}
