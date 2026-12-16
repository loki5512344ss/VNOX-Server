use anyhow::Result;
use tracing::{debug, warn};

use crate::{
    handler::chat::wire,
    net::{
        outbound::ServerMessage,
        state::{BroadcastMsg, State},
    },
    proto::v5,
};

pub async fn handle(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    request: v5::SendChatMessage,
    state: &State,
) -> Result<()> {
    let outcome: Result<std::result::Result<crate::proto::ChatMessage, ServerMessage>> = {
        let _access = state.access.read().await;
        async {
            let mut msg = wire::chat_message_from_request(request);
            let sess = match crate::domain::session::get(&state.sessions, session_id).await {
                Some(s) => s,
                None => {
                    return Ok(Err(wire::error(
                        v5::ErrorCode::AuthFailed,
                        "session not found",
                    )));
                }
            };
            if sess.channel_id.as_deref() != Some(msg.channel_id.as_str()) {
                return Ok(Err(wire::error(
                    v5::ErrorCode::Forbidden,
                    "join this channel before sending messages",
                )));
            }
            if !crate::domain::channels::get_channel(&state.channels, &msg.channel_id)
                .await
                .is_some_and(|channel| channel.kind == crate::domain::channels::ChannelKind::Text)
            {
                return Ok(Err(wire::error(
                    v5::ErrorCode::Forbidden,
                    "message channel must be a text channel",
                )));
            }
            if !state.rate_limiter.try_consume(session_id) {
                state.metrics.inc(&state.metrics.rate_limited_events);
                warn!("rate-limited session {session_id}");
                return Ok(Err(wire::error_with_retry(
                    v5::ErrorCode::RateLimited,
                    "you are sending messages too quickly",
                    1000,
                )));
            }
            msg.sender_id = sess.user_id.clone();
            if msg.timestamp == 0 {
                msg.timestamp = now_ms();
            }
            if !state.storage.save_webhook_message(&msg, None).await? {
                return Ok(Err(wire::error(
                    v5::ErrorCode::Conflict,
                    "message already exists",
                )));
            }
            state.metrics.inc(&state.metrics.messages_sent);
            let _ = state.broadcast.send(BroadcastMsg {
                channel_id: Some(msg.channel_id.clone()),
                exclude_session: None,
                target_session_id: None,
                data: wire::chat_event(&msg),
            });
            debug!(channel=%msg.channel_id,message_id=%msg.message_id,"chat message accepted");
            Ok(Ok(msg))
        }
        .await
    };
    match outcome? {
        Ok(msg) => {
            outbound
                .send(ServerMessage::SendChatMessageResult(
                    v5::SendChatMessageResult {
                        message: Some(wire::chat_message_to_v5(&msg)),
                    },
                ))
                .await
        }
        Err(error) => outbound.send(error).await,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
