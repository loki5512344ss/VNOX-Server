use anyhow::Result;
use prost::Message;
use tracing::debug;

use crate::proto::{PacketId, PingPayload, PongPayload};

use super::{Ctx, content, direct_message, e2ee, friends, guild};

pub async fn dispatch<S: crate::net::outbound::MessageSink + Send>(
    ctx: &mut Ctx<'_, S>,
    session_id: &str,
    pid: PacketId,
    payload: &[u8],
    addr: std::net::SocketAddr,
) -> Result<()> {
    match pid {
        PacketId::ClientFeatures => {
            super::node_settings::features(session_id, payload, ctx.state).await?
        }
        PacketId::NodeSettingsRequest => {
            super::node_settings::handle(ctx.outbound, session_id, payload, ctx.state).await?
        }
        PacketId::ForumRequest => {
            super::forum::handle(ctx.outbound, session_id, payload, ctx.state).await?
        }
        PacketId::ProfileUpdate => {
            super::profile::handle(ctx.outbound, session_id, payload, ctx.state).await?
        }
        PacketId::AttachmentUpload | PacketId::AttachmentFetch => {
            content::attachments::handle(ctx, session_id, pid, payload).await?;
        }
        PacketId::MediaControl => crate::media::handle(ctx, session_id, payload).await?,
        PacketId::WebhookCreate
        | PacketId::WebhookList
        | PacketId::WebhookRotate
        | PacketId::WebhookRevoke => {
            crate::webhooks::management::handle(ctx, session_id, pid, payload).await?;
        }
        PacketId::Ping => {
            let ping = PingPayload::decode(payload)?;
            ctx.outbound
                .send(crate::net::outbound::ServerMessage::Pong(PongPayload {
                    timestamp: ping.timestamp,
                }))
                .await?;
        }
        PacketId::DmStart => {
            direct_message::handle_dm_start(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::DmMessage => {
            direct_message::handle_dm_message(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::DmHistory => {
            direct_message::handle_dm_history(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::DmReadAck => {
            direct_message::handle_dm_read_ack(ctx.outbound, session_id, payload, ctx.state)
                .await?;
        }
        PacketId::GuildCreate => {
            guild::handle_guild_create(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::GuildDelete => {
            guild::handle_guild_delete(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::GuildList => {
            guild::handle_guild_list(ctx.outbound, session_id, ctx.state).await?;
        }
        PacketId::GuildMemberJoin => {
            guild::handle_guild_member_join(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::GuildMemberLeave => {
            guild::handle_guild_member_leave(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::GuildMemberKick => {
            guild::handle_guild_member_kick(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::RoleCreate => {
            guild::handle_role_create(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::RoleDelete => {
            guild::handle_role_delete(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::InviteCreate => {
            guild::handle_invite_create(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::InviteAccept => {
            guild::handle_invite_accept(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::InviteDelete => {
            guild::handle_invite_delete(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::GuildAuditLogFetch => {
            guild::handle_audit_log_fetch(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::GuildMemberListFetch => {
            guild::handle_member_list_fetch(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::GuildRoleAssign => {
            guild::handle_role_assign(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::GuildRoleUnassign => {
            guild::handle_role_unassign(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::GuildRoleListFetch => {
            guild::handle_role_list_fetch(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::PresenceUpdate => {
            content::presence::handle_presence_update(ctx.outbound, session_id, payload, ctx.state)
                .await?;
        }
        PacketId::PresenceSync => {
            content::presence::handle_presence_sync(ctx.outbound, session_id, ctx.state).await?;
        }
        PacketId::FriendRequest => {
            friends::handle_friend_request(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::FriendAccept => {
            friends::handle_friend_accept(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::FriendDecline => {
            friends::handle_friend_decline(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::FriendRemove => {
            friends::handle_friend_remove(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::FriendList => {
            friends::handle_friend_list(ctx.outbound, session_id, ctx.state).await?;
        }
        PacketId::BlockUser => {
            friends::handle_block_user(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::UnblockUser => {
            friends::handle_unblock_user(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::BlockList => {
            friends::handle_block_list(ctx.outbound, session_id, ctx.state).await?;
        }
        PacketId::E2eeDmKeyExchange => {
            e2ee::handle_e2ee_key_exchange(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::E2eeDmKeyExchangeAck => {
            e2ee::handle_e2ee_key_exchange_ack(ctx.outbound, session_id, payload, ctx.state)
                .await?;
        }
        PacketId::E2eeDmMessage => {
            e2ee::handle_e2ee_dm_message(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::E2eeDmHistory => {
            e2ee::handle_e2ee_dm_history(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::Disconnect => debug!("{addr} DISCONNECT"),
        other => debug!("{addr} unhandled {:?}", other),
    }
    Ok(())
}
