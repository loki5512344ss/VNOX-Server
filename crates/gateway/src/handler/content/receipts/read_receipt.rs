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

pub async fn handle_read_receipt(
    outbound: &mut impl crate::net::outbound::MessageSink,
    session_id: &str,
    req: v5::UpdateReadReceipt,
    state: &State,
) -> Result<()> {
    let Some(sess) = session::get(&state.sessions, session_id).await else {
        return outbound
            .send(wire::error(v5::ErrorCode::AuthFailed, "session not found"))
            .await;
    };
    if let Err(error) = state
        .storage
        .update_read_receipt(&req.channel_id, &sess.user_id, &req.last_read_message_id)
        .await
    {
        tracing::warn!(%error, "read receipt update failed");
        return outbound
            .send(wire::error(v5::ErrorCode::Internal, "internal error"))
            .await;
    }
    let event = v5::ReadReceiptEvent {
        channel_id: req.channel_id.clone(),
        user_id: sess.user_id,
        last_read_message_id: req.last_read_message_id,
    };
    let _ = state.broadcast.send(BroadcastMsg {
        channel_id: Some(req.channel_id),
        exclude_session: Some(session_id.into()),
        target_session_id: None,
        data: ServerMessage::ReadReceiptEvent(event),
    });
    outbound
        .send(ServerMessage::UpdateReadReceiptResult(
            v5::UpdateReadReceiptResult {},
        ))
        .await
}
