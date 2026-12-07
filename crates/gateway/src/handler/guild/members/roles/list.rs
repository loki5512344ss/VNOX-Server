use super::{
    AsyncRead, AsyncWrite, GuildRoleInfoPayload, GuildRoleListFetchPayload, GuildRoleListPayload,
    Message, PacketId, Result, State, io, send_err, session, to_payload,
};

/// Fetch all roles defined in a guild (visible to all members).
pub async fn handle_role_list_fetch(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    seq: &mut u32,
    session_id: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    let req = GuildRoleListFetchPayload::decode(payload)?;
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
            stream,
            seq,
            crate::proto::ErrorCode::PermissionDenied,
            "guild membership required",
        )
        .await?;
        return Ok(());
    }

    let rows = state.storage.list_guild_roles(&req.guild_id).await?;
    let roles: Vec<GuildRoleInfoPayload> = rows
        .into_iter()
        .map(|r| GuildRoleInfoPayload {
            id: r.id,
            guild_id: r.guild_id,
            name: r.name,
            color: r.color,
            permissions: r.permissions as u64,
            position: r.position,
        })
        .collect();
    let resp = GuildRoleListPayload {
        guild_id: req.guild_id,
        roles,
    };
    io::send_frame(stream, PacketId::GuildRoleList, seq, &to_payload(&resp)).await?;
    Ok(())
}
