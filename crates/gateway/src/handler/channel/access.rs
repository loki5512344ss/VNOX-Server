#[path = "create/create.rs"]
pub mod create;
#[path = "management/edit.rs"]
pub mod edit;
#[path = "join.rs"]
pub mod join;
#[path = "management/layout.rs"]
mod layout;
#[path = "membership/leave.rs"]
pub mod leave;

pub use create::{handle_channel_create, handle_channel_delete, handle_channel_list};
pub use edit::handle_channel_edit;
pub use join::join;
pub use leave::leave;

use crate::{
    net::state::{BroadcastMsg, State},
    proto::UserLeavePayload,
};

pub async fn broadcast_leave(state: &State, channel_id: &str, session_id: &str) {
    if let Some(sess) = crate::domain::session::get(&state.sessions, session_id).await {
        // Membership is session-scoped; a device remains until its last subscription leaves.
        for sid in crate::domain::channels::members(&state.channels, channel_id).await {
            if let Some(other) = crate::domain::session::get(&state.sessions, &sid).await
                && other.user_id == sess.user_id
            {
                return;
            }
        }
        let p = UserLeavePayload {
            channel_id: channel_id.into(),
            user_id: sess.user_id.clone(),
        };
        let _ = state.broadcast.send(BroadcastMsg {
            channel_id: Some(channel_id.into()),
            exclude_session: Some(session_id.into()),
            target_session_id: None,
            data: crate::net::outbound::ServerMessage::UserLeave((p).clone()),
        });
    }
}

async fn set_channel(state: &State, session_id: &str, ch: Option<String>) {
    if let Some(s) = state.sessions.write().await.get_mut(session_id) {
        s.channel_id = ch;
    }
}

async fn set_voice_channel(state: &State, session_id: &str, ch: Option<String>) {
    if let Some(s) = state.sessions.write().await.get_mut(session_id) {
        s.voice_channel_id = ch;
    }
}

/// Remove active subscriptions and UDP credentials when guild access is revoked.
pub async fn revoke_guild_access(state: &State, guild: &str, user: Option<&str>) {
    let sessions: Vec<_> = state
        .sessions
        .read()
        .await
        .values()
        .filter(|s| user.is_none_or(|u| u == s.user_id))
        .cloned()
        .collect();
    for sess in sessions {
        for (voice, ch) in [(false, sess.channel_id), (true, sess.voice_channel_id)] {
            let Some(ch) = ch else { continue };
            if !crate::domain::channels::get_channel(&state.channels, &ch)
                .await
                .is_some_and(|c| c.guild_id.as_deref() == Some(guild))
            {
                continue;
            }
            crate::domain::channels::leave(&state.channels, &ch, &sess.session_id).await;
            if voice {
                set_voice_channel(state, &sess.session_id, None).await;
                if let Some(tx) = &state.voice_member_tx {
                    let _=tx.send(serde_json::json!({"type":"leave","session_id":sess.session_id,"channel_id":ch,"user_id":sess.user_id}).to_string());
                }
                state.media.revoke(state, &sess.session_id).await;
                let event = crate::proto::VoiceState {
                    user_id: sess.user_id.clone(),
                    channel_id: ch.clone(),
                    state: "disconnected".into(),
                };
                let _ = state.broadcast.send(BroadcastMsg {
                    channel_id: None,
                    exclude_session: None,
                    target_session_id: Some(sess.session_id.clone()),
                    data: crate::net::outbound::ServerMessage::VoiceState((event).clone()),
                });
            } else {
                set_channel(state, &sess.session_id, None).await;
            }
            broadcast_leave(state, &ch, &sess.session_id).await;
        }
    }
}

/// Unknown structural kinds stay hidden from legacy clients that never opted in.
pub(super) fn visible_kind(
    kind: &crate::domain::channels::ChannelKind,
    session: &crate::domain::session::Session,
) -> bool {
    use crate::domain::channels::ChannelKind;
    match kind {
        ChannelKind::Category => session
            .capabilities
            .contains(&crate::proto::v5::Capability::ChannelStructure),
        ChannelKind::Forum => session
            .capabilities
            .contains(&crate::proto::v5::Capability::Forums),
        ChannelKind::Text | ChannelKind::Voice => true,
    }
}

/// Node capability is scoped to this exact authenticated account session. Device-key
/// lookup could accidentally inherit a different account's concurrently admitted role.
pub(super) async fn may_manage_session(
    state: &State,
    session: &crate::domain::session::Session,
    guild: Option<&str>,
) -> anyhow::Result<bool> {
    if guild.is_none() {
        return Ok(state.config.gateway.is_node_admin(&session.account_id));
    }
    may_manage(state, &session.user_id, guild).await
}

/// Guild authorization retains its existing device ownership/role model.
pub(super) async fn may_manage(
    state: &State,
    user: &str,
    guild: Option<&str>,
) -> anyhow::Result<bool> {
    let Some(guild) = guild else { return Ok(false) };
    let Some(info) = state.storage.get_guild(guild).await? else {
        return Ok(false);
    };
    if info.owner_id == user {
        return Ok(true);
    }
    if !state
        .storage
        .list_user_guilds(user)
        .await?
        .iter()
        .any(|g| g.id == guild)
    {
        return Ok(false);
    }
    let roles = state.storage.get_user_role_perms(guild, user).await?;
    Ok(
        crate::domain::permissions::Permissions::from_role_perms(&roles)
            .has(crate::domain::permissions::Permissions::MANAGE_CHANNELS),
    )
}

pub(super) async fn denied(
    outbound: &mut impl crate::net::outbound::MessageSink,
) -> anyhow::Result<()> {
    outbound
        .send(crate::net::outbound::ServerMessage::Error(
            crate::proto::ErrorPayload {
                code: crate::proto::ErrorCode::PermissionDenied as u32,
                message: "node administrator or guild MANAGE_CHANNELS permission required".into(),
            },
        ))
        .await
}

/// Caller serializes access mutation against joins. Revoke before removing cached channel metadata.
pub async fn revoke_channel(state: &State, channel: &str) {
    let sessions: Vec<_> = state
        .sessions
        .read()
        .await
        .values()
        .filter(|s| {
            s.channel_id.as_deref() == Some(channel)
                || s.voice_channel_id.as_deref() == Some(channel)
        })
        .cloned()
        .collect();
    for session in sessions {
        crate::domain::channels::leave(&state.channels, channel, &session.session_id).await;
        if session.channel_id.as_deref() == Some(channel) {
            set_channel(state, &session.session_id, None).await;
        }
        if session.voice_channel_id.as_deref() == Some(channel) {
            set_voice_channel(state, &session.session_id, None).await;
            if let Some(tx) = &state.voice_member_tx {
                let _ = tx.send(
                    serde_json::json!({"type":"leave","session_id":session.session_id}).to_string(),
                );
            }
            state.media.revoke(state, &session.session_id).await;
            let event = crate::proto::VoiceState {
                user_id: session.user_id,
                channel_id: channel.into(),
                state: "disconnected".into(),
            };
            let _ = state.broadcast.send(BroadcastMsg {
                channel_id: None,
                exclude_session: None,
                target_session_id: Some(session.session_id.clone()),
                data: crate::net::outbound::ServerMessage::VoiceState((event).clone()),
            });
        }
        broadcast_leave(state, channel, &session.session_id).await;
    }
}

/// Removing voice permission also invalidates existing relay credentials and screen shares.
pub async fn recheck_voice_permissions(
    state: &State,
    guild: &str,
    user: Option<&str>,
) -> anyhow::Result<()> {
    let owner = state.storage.get_guild(guild).await?.map(|g| g.owner_id);
    let sessions: Vec<_> = state
        .sessions
        .read()
        .await
        .values()
        .filter(|s| user.is_none_or(|u| u == s.user_id))
        .cloned()
        .collect();
    for session in sessions {
        let Some(channel) = session.voice_channel_id else {
            continue;
        };
        if !crate::domain::channels::get_channel(&state.channels, &channel)
            .await
            .is_some_and(|c| c.guild_id.as_deref() == Some(guild))
        {
            continue;
        }
        if owner.as_deref() == Some(&session.user_id) {
            continue;
        }
        let roles = state
            .storage
            .get_user_role_perms(guild, &session.user_id)
            .await?;
        if crate::domain::permissions::Permissions::from_role_perms(&roles)
            .has(crate::domain::permissions::Permissions::VOICE_SPEAK)
        {
            continue;
        }
        crate::domain::channels::leave(&state.channels, &channel, &session.session_id).await;
        set_voice_channel(state, &session.session_id, None).await;
        if let Some(tx) = &state.voice_member_tx {
            let _ = tx.send(
                serde_json::json!({"type":"leave","session_id":session.session_id}).to_string(),
            );
        }
        state.media.revoke(state, &session.session_id).await;
        let event = crate::proto::VoiceState {
            user_id: session.user_id,
            channel_id: channel,
            state: "disconnected".into(),
        };
        let _ = state.broadcast.send(BroadcastMsg {
            channel_id: None,
            exclude_session: None,
            target_session_id: Some(session.session_id.clone()),
            data: crate::net::outbound::ServerMessage::VoiceState((event).clone()),
        });
    }
    Ok(())
}

/// Queue global metadata while the caller still serializes its channel mutation.
/// This helper performs no socket I/O and never reacquires the access lock.
#[cfg(test)]
#[path = "../../../tests/handlers/channel_admin/main.rs"]
mod admin_tests;

#[path = "delivery/notifications.rs"]
mod notifications;
pub use notifications::may_deliver_metadata;
pub(super) use notifications::{notify_global, notify_guild, notify_scope_locked};
