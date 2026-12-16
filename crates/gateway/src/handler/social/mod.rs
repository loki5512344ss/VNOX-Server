//! LNEx v5 social message group: DMs, E2EE DMs, friends, blocks and presence.
use anyhow::Result;

use crate::{
    handler::{Ctx, content::presence, direct_message, e2ee, friends},
    net::outbound::MessageSink,
    proto::v5::client_frame::Body,
};

#[path = "wire.rs"]
pub(crate) mod wire;

pub fn handles(body: &Body) -> bool {
    matches!(
        body,
        Body::StartDm(_)
            | Body::SendDm(_)
            | Body::GetDmHistory(_)
            | Body::AckDmRead(_)
            | Body::ExchangeE2eeDmKey(_)
            | Body::AckE2eeDmKeyExchange(_)
            | Body::SendE2eeDm(_)
            | Body::GetE2eeDmHistory(_)
            | Body::RequestFriend(_)
            | Body::AcceptFriend(_)
            | Body::DeclineFriend(_)
            | Body::RemoveFriend(_)
            | Body::ListFriends(_)
            | Body::BlockUser(_)
            | Body::UnblockUser(_)
            | Body::ListBlocks(_)
            | Body::UpdatePresence(_)
            | Body::SyncPresence(_)
    )
}

/// Execute one migrated social request; the caller sets the frame request id on `ctx.outbound`.
///
/// # Errors
/// Propagates transport failures; operation failures are sent as top-level `Error`.
pub async fn handle<S: MessageSink + Send>(
    ctx: &mut Ctx<'_, S>,
    session_id: &str,
    body: Body,
) -> Result<()> {
    match body {
        Body::StartDm(req) => {
            direct_message::handle_dm_start(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::SendDm(req) => {
            direct_message::handle_dm_message(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::GetDmHistory(req) => {
            direct_message::handle_dm_history(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::AckDmRead(req) => {
            direct_message::handle_dm_read_ack(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::ExchangeE2eeDmKey(req) => {
            e2ee::handle_e2ee_key_exchange(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::AckE2eeDmKeyExchange(req) => {
            e2ee::handle_e2ee_key_exchange_ack(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::SendE2eeDm(req) => {
            e2ee::handle_e2ee_dm_message(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::GetE2eeDmHistory(req) => {
            e2ee::handle_e2ee_dm_history(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::RequestFriend(req) => {
            friends::handle_friend_request(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::AcceptFriend(req) => {
            friends::handle_friend_accept(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::DeclineFriend(req) => {
            friends::handle_friend_decline(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::RemoveFriend(req) => {
            friends::handle_friend_remove(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::ListFriends(_) => {
            friends::handle_friend_list(ctx.outbound, session_id, ctx.state).await
        }
        Body::BlockUser(req) => {
            friends::handle_block_user(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::UnblockUser(req) => {
            friends::handle_unblock_user(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::ListBlocks(_) => {
            friends::handle_block_list(ctx.outbound, session_id, ctx.state).await
        }
        Body::UpdatePresence(req) => {
            presence::handle_presence_update(ctx.outbound, session_id, req, ctx.state).await
        }
        Body::SyncPresence(_) => {
            presence::handle_presence_sync(ctx.outbound, session_id, ctx.state).await
        }
        _ => Ok(()),
    }
}
