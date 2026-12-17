//! LNEx v5 chat and channel message group dispatcher.
use anyhow::Result;

use crate::{
    handler::{Ctx, channel, content},
    net::outbound::ServerMessage,
    proto::v5::{self, client_frame::Body},
};

pub(crate) mod wire;

pub fn handles(body: &Body) -> bool {
    matches!(
        body,
        Body::JoinChannel(_)
            | Body::LeaveChannel(_)
            | Body::CreateChannel(_)
            | Body::DeleteChannel(_)
            | Body::EditChannel(_)
            | Body::ListChannels(_)
            | Body::SendChatMessage(_)
            | Body::AddReaction(_)
            | Body::RemoveReaction(_)
            | Body::EditMessage(_)
            | Body::DeleteMessage(_)
            | Body::StartTyping(_)
            | Body::UpdateReadReceipt(_)
    )
}

/// Execute one migrated chat or channel request. Success bodies and top-level
/// errors are written through `ctx.outbound`, which carries the frame request id.
pub async fn handle<S: crate::net::outbound::MessageSink>(
    ctx: &mut Ctx<'_, S>,
    session_id: &str,
    body: Body,
    addr: std::net::SocketAddr,
) -> Result<()> {
    match body {
        Body::JoinChannel(request) => {
            channel::join(
                ctx.outbound,
                session_id,
                &request.channel_id,
                ctx.state,
                addr,
            )
            .await
        }
        Body::LeaveChannel(request) => {
            channel::leave(ctx.outbound, session_id, &request.channel_id, ctx.state).await?;
            ctx.outbound
                .send(ServerMessage::LeaveChannelResult(v5::LeaveChannelResult {}))
                .await
        }
        Body::CreateChannel(request) => {
            channel::handle_channel_create(ctx.outbound, session_id, request, ctx.state).await
        }
        Body::DeleteChannel(request) => {
            channel::handle_channel_delete(ctx.outbound, session_id, request, ctx.state).await
        }
        Body::EditChannel(request) => {
            channel::handle_channel_edit(ctx.outbound, session_id, request, ctx.state).await
        }
        Body::ListChannels(request) => {
            channel::handle_channel_list(ctx.outbound, session_id, request, ctx.state).await
        }
        Body::SendChatMessage(request) => {
            content::chat::handle(ctx.outbound, session_id, request, ctx.state).await
        }
        Body::AddReaction(request) => {
            content::reaction::handle_reaction_add(ctx.outbound, session_id, request, ctx.state)
                .await
        }
        Body::RemoveReaction(request) => {
            content::reaction::handle_reaction_remove(ctx.outbound, session_id, request, ctx.state)
                .await
        }
        Body::EditMessage(request) => {
            content::message_edit::handle_message_edit(ctx.outbound, session_id, request, ctx.state)
                .await
        }
        Body::DeleteMessage(request) => {
            content::message_edit::handle_message_delete(
                ctx.outbound,
                session_id,
                request,
                ctx.state,
            )
            .await
        }
        Body::StartTyping(request) => {
            content::typing::handle_typing_start(ctx.outbound, session_id, request, ctx.state).await
        }
        Body::UpdateReadReceipt(request) => {
            content::read_receipt::handle_read_receipt(ctx.outbound, session_id, request, ctx.state)
                .await
        }
        _ => Ok(()),
    }
}
