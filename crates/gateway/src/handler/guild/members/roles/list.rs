use crate::{
    domain::session,
    net::state::State,
    proto::v5::{ListGuildRoles, ListGuildRolesResult, RoleInfo},
};
use anyhow::Result;

use super::super::{send_err, wire};

/// Fetch all roles defined in a guild (visible to all members).
pub async fn handle_role_list_fetch(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: ListGuildRoles,
    state: &State,
) -> Result<()> {
    let Some(sess) = session::get(&state.sessions, session_id).await else {
        return Ok(());
    };
    if !state
        .storage
        .list_user_guilds(&sess.user_id)
        .await?
        .iter()
        .any(|g| g.id == req.guild_id)
    {
        send_err(
            outbound,
            crate::proto::ErrorCode::PermissionDenied,
            "guild membership required",
        )
        .await?;
        return Ok(());
    }

    let rows = state.storage.list_guild_roles(&req.guild_id).await?;
    let roles: Vec<RoleInfo> = rows
        .into_iter()
        .map(|r| RoleInfo {
            id: r.id,
            guild_id: r.guild_id,
            name: r.name,
            color: r.color,
            permissions: wire::permissions_wire(r.permissions as u64),
            position: r.position,
        })
        .collect();
    let resp = ListGuildRolesResult {
        guild_id: req.guild_id,
        roles,
    };
    outbound
        .send(crate::net::outbound::ServerMessage::ListGuildRolesResult(
            resp,
        ))
        .await?;
    Ok(())
}
