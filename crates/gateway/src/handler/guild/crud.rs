use anyhow::Result;
use tracing::debug;

use crate::{
    domain::session,
    net::state::State,
    proto::v5::{CreateGuild, CreateGuildResult, DeleteGuild, DeleteGuildResult, GuildInfo},
};

use super::send_err;

pub async fn handle_guild_create(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: CreateGuild,
    state: &State,
) -> Result<()> {
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    if req.name.len() < 2 || req.name.len() > 100 {
        send_err(
            outbound,
            crate::proto::ErrorCode::InvalidPacket,
            "guild name must be 2-100 chars",
        )
        .await?;
        return Ok(());
    }

    let guild_id = state.storage.create_guild(&sess.user_id, &req.name).await?;
    let guild = state
        .storage
        .get_guild(&guild_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("guild not found after create"))?;

    let info = GuildInfo {
        id: guild.id.clone(),
        owner_id: guild.owner_id,
        name: guild.name,
        member_count: guild.member_count,
        created_at: guild.created_at,
    };

    outbound
        .send(crate::net::outbound::ServerMessage::CreateGuildResult(
            CreateGuildResult { guild: Some(info) },
        ))
        .await?;

    debug!(
        "guild: {} created {} (owner={})",
        sess.nickname, guild_id, sess.user_id
    );
    Ok(())
}

pub async fn handle_guild_delete(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: DeleteGuild,
    state: &State,
) -> Result<()> {
    let guard = state.access.write().await;
    let sess = session::get(&state.sessions, session_id)
        .await
        .ok_or_else(|| anyhow::anyhow!("session not found"))?;

    let guild = state
        .storage
        .get_guild(&req.guild_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("guild not found"))?;
    if guild.owner_id != sess.user_id {
        drop(guard);
        send_err(
            outbound,
            crate::proto::ErrorCode::PermissionDenied,
            "only owner can delete guild",
        )
        .await?;
        return Ok(());
    }

    if state.storage.guild_has_forum_topics(&req.guild_id).await? {
        drop(guard);
        send_err(
            outbound,
            crate::proto::ErrorCode::PermissionDenied,
            "guild contains forum topics; deletion is disabled to preserve them",
        )
        .await?;
        return Ok(());
    }

    crate::handler::channel::revoke_guild_access(state, &req.guild_id, None).await;
    state.storage.delete_guild(&req.guild_id).await?;
    state
        .storage
        .append_audit_log(
            &req.guild_id,
            &sess.user_id,
            "GUILD_DELETE",
            None,
            None,
            None,
        )
        .await?;

    drop(guard);
    outbound
        .send(crate::net::outbound::ServerMessage::DeleteGuildResult(
            DeleteGuildResult {
                guild_id: req.guild_id,
            },
        ))
        .await?;
    Ok(())
}
