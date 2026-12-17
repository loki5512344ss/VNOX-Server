use anyhow::Result;

use crate::{
    domain::{permissions::Permissions, session},
    net::state::State,
    proto::v5::{
        JoinGuild, JoinGuildResult, KickGuildMember, KickGuildMemberResult, LeaveGuild,
        LeaveGuildResult, UserRoleUpdatedEvent,
    },
};

use super::send_err;

pub async fn handle_guild_member_join(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: JoinGuild,
    state: &State,
) -> Result<()> {
    let guard = state.access.write().await;
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    if !state
        .storage
        .list_user_guilds(&sess.user_id)
        .await?
        .iter()
        .any(|g| g.id == req.guild_id)
    {
        drop(guard);
        send_err(
            outbound,
            crate::proto::ErrorCode::PermissionDenied,
            "a valid invitation is required",
        )
        .await?;
        return Ok(());
    }
    state
        .storage
        .add_guild_member(&req.guild_id, &sess.user_id)
        .await?;

    let roles = state
        .storage
        .get_user_roles(&req.guild_id, &sess.user_id)
        .await?;
    let color = roles
        .iter()
        .max_by_key(|r| r.position)
        .map(|r| r.color.clone())
        .unwrap_or_else(|| "#ffffff".into());

    drop(guard);
    outbound
        .send(crate::net::outbound::ServerMessage::JoinGuildResult(
            JoinGuildResult {
                guild_id: req.guild_id.clone(),
            },
        ))
        .await?;

    outbound
        .send(crate::net::outbound::ServerMessage::UserRoleUpdatedEvent(
            UserRoleUpdatedEvent {
                user_id: sess.user_id.clone(),
                guild_id: req.guild_id,
                color,
            },
        ))
        .await?;
    Ok(())
}

pub async fn handle_guild_member_leave(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: LeaveGuild,
    state: &State,
) -> Result<()> {
    let guard = state.access.write().await;
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    let target = if req.user_id.is_empty() {
        sess.user_id.clone()
    } else {
        req.user_id.clone()
    };
    let owner = state
        .storage
        .get_guild(&req.guild_id)
        .await?
        .is_some_and(|g| g.owner_id == target);
    if target != sess.user_id || owner {
        drop(guard);
        send_err(
            outbound,
            crate::proto::ErrorCode::PermissionDenied,
            "only a non-owner may leave their own membership",
        )
        .await?;
        return Ok(());
    }
    state
        .storage
        .remove_guild_member(&req.guild_id, target.as_str())
        .await?;
    crate::handler::channel::revoke_guild_access(state, &req.guild_id, Some(&target)).await;
    drop(guard);
    outbound
        .send(crate::net::outbound::ServerMessage::LeaveGuildResult(
            LeaveGuildResult {
                guild_id: req.guild_id,
                user_id: target,
            },
        ))
        .await?;
    Ok(())
}

pub async fn handle_guild_member_kick(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: KickGuildMember,
    state: &State,
) -> Result<()> {
    let guard = state.access.write().await;
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    if !super::require_perm(
        state,
        &req.guild_id,
        &sess.user_id,
        Permissions::KICK_MEMBERS,
    )
    .await?
    {
        drop(guard);
        send_err(
            outbound,
            crate::proto::ErrorCode::PermissionDenied,
            "missing KICK_MEMBERS permission",
        )
        .await?;
        return Ok(());
    }

    if state
        .storage
        .get_guild(&req.guild_id)
        .await?
        .is_some_and(|g| g.owner_id == req.user_id)
    {
        drop(guard);
        send_err(
            outbound,
            crate::proto::ErrorCode::PermissionDenied,
            "guild owner cannot be kicked",
        )
        .await?;
        return Ok(());
    }
    state
        .storage
        .remove_guild_member(&req.guild_id, &req.user_id)
        .await?;
    crate::handler::channel::revoke_guild_access(state, &req.guild_id, Some(&req.user_id)).await;
    state
        .storage
        .append_audit_log(
            &req.guild_id,
            &sess.user_id,
            "MEMBER_KICK",
            Some(&req.user_id),
            Some("member"),
            None,
        )
        .await?;
    drop(guard);
    outbound
        .send(crate::net::outbound::ServerMessage::KickGuildMemberResult(
            KickGuildMemberResult {
                guild_id: req.guild_id,
                user_id: req.user_id,
            },
        ))
        .await?;
    Ok(())
}
