use anyhow::Result;

use crate::{
    domain::session,
    handler::chat::wire,
    net::{
        outbound::ServerMessage,
        state::{BroadcastMsg, State},
    },
    proto::v5,
};

pub async fn handle_typing_start(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    request: v5::StartTyping,
    state: &State,
) -> Result<()> {
    let Some(sess) = session::get(&state.sessions, session_id).await else {
        return outbound
            .send(wire::error(v5::ErrorCode::AuthFailed, "session not found"))
            .await;
    };
    let event = v5::TypingEvent {
        user_id: sess.user_id,
        nickname: sess.nickname,
        channel_id: request.channel_id.clone(),
    };
    let _ = state.broadcast.send(BroadcastMsg {
        channel_id: Some(request.channel_id),
        exclude_session: Some(session_id.into()),
        target_session_id: None,
        data: ServerMessage::TypingEvent(event),
    });
    outbound
        .send(ServerMessage::StartTypingResult(v5::StartTypingResult {}))
        .await
}
