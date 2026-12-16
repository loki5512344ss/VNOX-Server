use super::{BroadcastMsg, State, visible_kind};
use crate::{domain::channels::ChannelKind, handler::chat::wire};

pub(crate) fn notify_global(
    state: &State,
    exclude: Option<&str>,
    data: crate::net::outbound::ServerMessage,
) {
    let _ = state.broadcast.send(BroadcastMsg {
        channel_id: None,
        exclude_session: exclude.map(str::to_owned),
        target_session_id: None,
        data,
    });
}

/// Global metadata is public to authenticated sessions; guild metadata is restricted to persisted members.
pub(crate) async fn notify_guild(
    state: &State,
    guild: Option<&str>,
    exclude: Option<&str>,
    data: crate::net::outbound::ServerMessage,
) -> anyhow::Result<()> {
    let _access = state.access.read().await;
    notify_scope_locked(state, guild, exclude, data).await
}

/// Caller holds the access guard so a mutation and its metadata queue remain ordered.
pub(crate) async fn notify_scope_locked(
    state: &State,
    guild: Option<&str>,
    exclude: Option<&str>,
    data: crate::net::outbound::ServerMessage,
) -> anyhow::Result<()> {
    let Some(guild) = guild else {
        notify_global(state, exclude, data);
        return Ok(());
    };
    let members = state.storage.list_guild_members(guild).await?;
    let sessions: Vec<_> = state
        .sessions
        .read()
        .await
        .values()
        .filter(|session| {
            Some(session.session_id.as_str()) != exclude
                && members
                    .iter()
                    .any(|member| member.user_id == session.user_id)
        })
        .map(|session| session.session_id.clone())
        .collect();
    for target in sessions {
        let _ = state.broadcast.send(BroadcastMsg {
            channel_id: None,
            exclude_session: None,
            target_session_id: Some(target),
            data: data.clone(),
        });
    }
    Ok(())
}

/// Creation/rename payloads queued before removal must not disclose new metadata afterwards.
pub async fn may_deliver_metadata(
    state: &State,
    recipient: &str,
    message: &crate::net::outbound::ServerMessage,
) -> bool {
    let Some(recipient_session) = crate::domain::session::get(&state.sessions, recipient).await
    else {
        return false;
    };
    let guild = match message {
        crate::net::outbound::ServerMessage::ChannelCreatedEvent(message) => {
            use crate::proto::v5::Capability;
            let kind = wire::channel_kind_from_v5(message.kind);
            if (kind == Some(ChannelKind::Category)
                && !recipient_session
                    .capabilities
                    .contains(&Capability::ChannelStructure))
                || (kind == Some(ChannelKind::Forum)
                    && !recipient_session.capabilities.contains(&Capability::Forums))
            {
                return false;
            }
            message.guild_id.clone()
        }
        crate::net::outbound::ServerMessage::ChannelEditedEvent(message) => {
            match crate::domain::channels::get_channel(&state.channels, &message.channel_id).await {
                Some(channel) => {
                    if !visible_kind(&channel.kind, &recipient_session) {
                        return false;
                    }
                    channel.guild_id
                }
                None => return false,
            }
        }
        _ => return true,
    };
    let Some(guild) = guild else { return true };
    let Some(session) = crate::domain::session::get(&state.sessions, recipient).await else {
        return false;
    };
    state
        .storage
        .list_user_guilds(&session.user_id)
        .await
        .is_ok_and(|guilds| guilds.iter().any(|g| g.id == guild))
}
