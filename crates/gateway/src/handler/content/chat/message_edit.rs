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

pub async fn handle_message_edit(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    edit: v5::EditMessage,
    state: &State,
) -> Result<()> {
    let message: Result<ServerMessage> = {
        let _access = state.access.read().await;
        async {
            let Some(sess) = session::get(&state.sessions, session_id).await else {
                return Ok(wire::error(v5::ErrorCode::AuthFailed, "session not found"));
            };
            if sess.channel_id.as_deref() != Some(edit.channel_id.as_str()) {
                return Ok(wire::error(
                    v5::ErrorCode::Forbidden,
                    "join this channel before editing messages",
                ));
            }
            let Some(sender) = state.storage.get_message_sender(&edit.message_id).await? else {
                return Ok(wire::error(v5::ErrorCode::NotFound, "message not found"));
            };
            if sender != sess.user_id {
                return Ok(wire::error(
                    v5::ErrorCode::Forbidden,
                    "only the sender can edit this message",
                ));
            }
            let Some(msg) = state.storage.get_message(&edit.message_id).await? else {
                return Ok(wire::error(v5::ErrorCode::NotFound, "message not found"));
            };
            if msg.channel_id != edit.channel_id
                || !crate::domain::channels::get_channel(&state.channels, &msg.channel_id)
                    .await
                    .is_some_and(|channel| {
                        channel.kind == crate::domain::channels::ChannelKind::Text
                    })
            {
                return Ok(wire::error(
                    v5::ErrorCode::Forbidden,
                    "message does not belong to this text channel",
                ));
            }
            state
                .storage
                .edit_message(&edit.message_id, &edit.content)
                .await?;
            let broadcast_msg = crate::proto::ChatMessage {
                message_id: edit.message_id.clone(),
                channel_id: edit.channel_id.clone(),
                sender_id: sess.user_id.clone(),
                content: edit.content.clone(),
                timestamp: msg.timestamp,
                edited: true,
                reply_to: msg.reply_to.clone(),
            };
            let _ = state.broadcast.send(BroadcastMsg {
                channel_id: Some(edit.channel_id.clone()),
                exclude_session: None,
                target_session_id: None,
                data: ServerMessage::MessageEditedEvent(v5::MessageEditedEvent {
                    message: Some(wire::chat_message_to_v5(&broadcast_msg)),
                }),
            });
            debug!(
                "edit {} {}:{}",
                sess.nickname, edit.channel_id, edit.message_id
            );
            Ok(ServerMessage::EditMessageResult(v5::EditMessageResult {}))
        }
        .await
    };
    outbound.send(message?).await
}

pub async fn handle_message_delete(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    delete: v5::DeleteMessage,
    state: &State,
) -> Result<()> {
    let message: Result<ServerMessage> = {
        let _access = state.access.read().await;
        async {
            let Some(sess) = session::get(&state.sessions, session_id).await else {
                return Ok(wire::error(v5::ErrorCode::AuthFailed, "session not found"));
            };
            if sess.channel_id.as_deref() != Some(delete.channel_id.as_str()) {
                return Ok(wire::error(
                    v5::ErrorCode::Forbidden,
                    "join this channel before deleting messages",
                ));
            }
            let Some(sender) = state.storage.get_message_sender(&delete.message_id).await? else {
                return Ok(wire::error(v5::ErrorCode::NotFound, "message not found"));
            };
            if sender != sess.user_id {
                return Ok(wire::error(
                    v5::ErrorCode::Forbidden,
                    "only the sender can delete this message",
                ));
            }
            let Some(msg) = state.storage.get_message(&delete.message_id).await? else {
                return Ok(wire::error(v5::ErrorCode::NotFound, "message not found"));
            };
            if msg.channel_id != delete.channel_id
                || !crate::domain::channels::get_channel(&state.channels, &msg.channel_id)
                    .await
                    .is_some_and(|channel| {
                        channel.kind == crate::domain::channels::ChannelKind::Text
                    })
            {
                return Ok(wire::error(
                    v5::ErrorCode::Forbidden,
                    "message does not belong to this text channel",
                ));
            }
            state.storage.delete_message(&delete.message_id).await?;
            let _ = state.broadcast.send(BroadcastMsg {
                channel_id: Some(delete.channel_id.clone()),
                exclude_session: None,
                target_session_id: None,
                data: ServerMessage::MessageDeletedEvent(v5::MessageDeletedEvent {
                    message_id: delete.message_id.clone(),
                    channel_id: delete.channel_id.clone(),
                }),
            });
            debug!(
                "delete {} {}:{}",
                sess.nickname, delete.channel_id, delete.message_id
            );
            Ok(ServerMessage::DeleteMessageResult(
                v5::DeleteMessageResult {},
            ))
        }
        .await
    };
    outbound.send(message?).await
}
