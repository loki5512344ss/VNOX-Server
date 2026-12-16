use anyhow::Result;

use crate::{
    domain::session,
    net::state::State,
    proto::v5::{GuildInfo, ListGuildsResult, UserRoleUpdatedEvent},
};

pub async fn handle_guild_list(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    let rows = state.storage.list_user_guilds(&sess.user_id).await?;
    let guilds: Vec<GuildInfo> = rows
        .iter()
        .map(|g| GuildInfo {
            id: g.id.clone(),
            owner_id: g.owner_id.clone(),
            name: g.name.clone(),
            member_count: g.member_count,
            created_at: g.created_at,
        })
        .collect();

    for g in &rows {
        let roles = state.storage.get_user_roles(&g.id, &sess.user_id).await?;
        let color = roles
            .iter()
            .max_by_key(|r| r.position)
            .map(|r| r.color.clone())
            .unwrap_or_else(|| "#ffffff".into());
        outbound
            .send(crate::net::outbound::ServerMessage::UserRoleUpdatedEvent(
                UserRoleUpdatedEvent {
                    user_id: sess.user_id.clone(),
                    guild_id: g.id.clone(),
                    color,
                },
            ))
            .await?;
    }

    outbound
        .send(crate::net::outbound::ServerMessage::ListGuildsResult(
            ListGuildsResult { guilds },
        ))
        .await?;
    Ok(())
}
