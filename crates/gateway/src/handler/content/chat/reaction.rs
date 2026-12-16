use anyhow::Result;
use tracing::debug;

use crate::{
    domain::session,
    handler::chat::wire,
    net::{
        outbound::ServerMessage,
        state::{BroadcastMsg, State},
    },
    proto::v5,
};

pub async fn handle_reaction_add(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    request: v5::AddReaction,
    state: &State,
) -> Result<()> {
    let message: Result<ServerMessage> = {
        let _access = state.access.read().await;
        async {
            let Some(sess) = session::get(&state.sessions, session_id).await else {
                return Ok(wire::error(v5::ErrorCode::AuthFailed, "session not found"));
            };
            if sess.channel_id.as_deref() != Some(request.channel_id.as_str()) {
                return Ok(wire::error(
                    v5::ErrorCode::Forbidden,
                    "join this channel before reacting",
                ));
            }
            let Some(message) = state.storage.get_message(&request.message_id).await? else {
                return Ok(wire::error(v5::ErrorCode::NotFound, "message not found"));
            };
            if message.channel_id != request.channel_id
                || !crate::domain::channels::get_channel(&state.channels, &message.channel_id)
                    .await
                    .is_some_and(|channel| {
                        channel.kind == crate::domain::channels::ChannelKind::Text
                    })
            {
                return Ok(wire::error(
                    v5::ErrorCode::Forbidden,
                    "reaction channel must be a text channel in this channel",
                ));
            }
            state
                .storage
                .add_reaction(&request.message_id, &sess.user_id, &request.emoji)
                .await?;
            let event = v5::ReactionAddedEvent {
                message_id: request.message_id.clone(),
                channel_id: request.channel_id.clone(),
                emoji: request.emoji.clone(),
                user_id: sess.user_id.clone(),
            };
            let _ = state.broadcast.send(BroadcastMsg {
                channel_id: Some(request.channel_id.clone()),
                exclude_session: None,
                target_session_id: None,
                data: ServerMessage::ReactionAddedEvent(event),
            });
            debug!(
                "reaction {} +{} on {}",
                sess.nickname, request.emoji, request.message_id
            );
            Ok(ServerMessage::AddReactionResult(v5::AddReactionResult {}))
        }
        .await
    };
    outbound.send(message?).await
}

pub async fn handle_reaction_remove(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    request: v5::RemoveReaction,
    state: &State,
) -> Result<()> {
    let message: Result<ServerMessage> = {
        let _access = state.access.read().await;
        async {
            let Some(sess) = session::get(&state.sessions, session_id).await else {
                return Ok(wire::error(v5::ErrorCode::AuthFailed, "session not found"));
            };
            if sess.channel_id.as_deref() != Some(request.channel_id.as_str()) {
                return Ok(wire::error(
                    v5::ErrorCode::Forbidden,
                    "join this channel before reacting",
                ));
            }
            let Some(message) = state.storage.get_message(&request.message_id).await? else {
                return Ok(wire::error(v5::ErrorCode::NotFound, "message not found"));
            };
            if message.channel_id != request.channel_id
                || !crate::domain::channels::get_channel(&state.channels, &message.channel_id)
                    .await
                    .is_some_and(|channel| {
                        channel.kind == crate::domain::channels::ChannelKind::Text
                    })
            {
                return Ok(wire::error(
                    v5::ErrorCode::Forbidden,
                    "reaction channel must be a text channel in this channel",
                ));
            }
            let has = state
                .storage
                .has_user_reacted(&request.message_id, &sess.user_id, &request.emoji)
                .await?;
            if has {
                state
                    .storage
                    .remove_reaction(&request.message_id, &sess.user_id, &request.emoji)
                    .await?;
                let event = v5::ReactionRemovedEvent {
                    message_id: request.message_id.clone(),
                    channel_id: request.channel_id.clone(),
                    emoji: request.emoji.clone(),
                    user_id: sess.user_id.clone(),
                };
                let _ = state.broadcast.send(BroadcastMsg {
                    channel_id: Some(request.channel_id.clone()),
                    exclude_session: None,
                    target_session_id: None,
                    data: ServerMessage::ReactionRemovedEvent(event),
                });
                debug!(
                    "reaction {} -{} on {}",
                    sess.nickname, request.emoji, request.message_id
                );
            }
            Ok(ServerMessage::RemoveReactionResult(
                v5::RemoveReactionResult {},
            ))
        }
        .await
    };
    outbound.send(message?).await
}
