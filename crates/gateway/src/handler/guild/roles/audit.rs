use anyhow::Result;

use crate::{
    domain::permissions::Permissions,
    net::state::State,
    proto::v5::{self, AuditLogEntry, GetGuildAuditLog, GetGuildAuditLogResult},
};

/// Fetch audit log entries for a guild (admin-only: requires VIEW_AUDIT_LOG or owner).
pub async fn handle_audit_log_fetch(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: GetGuildAuditLog,
    state: &State,
) -> Result<()> {
    let sess = match crate::domain::session::get(&state.sessions, session_id).await {
        Some(s) => s,
        None => return Ok(()),
    };

    // Permission check: owner always passes; otherwise require VIEW_AUDIT_LOG.
    // We reuse the existing helper via the same logic.
    let allowed = if let Some(g) = state.storage.get_guild(&req.guild_id).await?
        && g.owner_id == sess.user_id
    {
        true
    } else {
        // No VIEW_AUDIT_LOG bit defined yet — fall back to MANAGE_GUILD.
        let perms = state
            .storage
            .get_user_role_perms(&req.guild_id, &sess.user_id)
            .await?;
        Permissions::from_role_perms(&perms).has(Permissions::MANAGE_GUILD)
    };

    if !allowed {
        outbound
            .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
                code: v5::ErrorCode::Forbidden as i32,
                message: "audit log access requires MANAGE_GUILD".into(),
                retry_after_ms: 0,
                protocol_min: 0,
                protocol_max: 0,
            }))
            .await?;
        return Ok(());
    }

    let limit = req.limit.clamp(1, 200);
    let rows = state.storage.get_audit_log(&req.guild_id, limit).await?;
    let entries: Vec<AuditLogEntry> = rows
        .into_iter()
        .map(|r| AuditLogEntry {
            id: r.id,
            guild_id: r.guild_id,
            actor_id: r.actor_id,
            action: super::wire::audit_action(&r.action),
            target_id: r.target_id,
            target_type: super::wire::audit_target_type(r.target_type.as_deref())
                .unwrap_or_default(),
            reason: r.reason,
            created_at: r.created_at,
        })
        .collect();
    let resp = GetGuildAuditLogResult {
        guild_id: req.guild_id,
        entries,
    };
    outbound
        .send(crate::net::outbound::ServerMessage::GetGuildAuditLogResult(
            resp,
        ))
        .await?;
    Ok(())
}
