use anyhow::Result;

use crate::{
    domain::session,
    net::state::State,
    proto::v5::{self, FriendInfo, PresenceStatus},
};

pub async fn handle_friend_list(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    let friend_ids = state.storage.list_friends(&sess.user_id).await?;
    let mut friends = Vec::new();
    let presences = state.presences.read().await;

    for fid in &friend_ids {
        let nick = state.storage.get_nickname(fid).await?.unwrap_or_default();
        let presence = presences.get(fid);
        friends.push(FriendInfo {
            user_id: fid.clone(),
            nickname: nick,
            status: presence
                .map(|p| p.status)
                .unwrap_or(PresenceStatus::Offline as i32),
            since: 0,
        });
    }

    outbound
        .send(crate::net::outbound::ServerMessage::ListFriendsResult(
            v5::ListFriendsResult { friends },
        ))
        .await?;
    Ok(())
}
