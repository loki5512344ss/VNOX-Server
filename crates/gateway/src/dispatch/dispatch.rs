use anyhow::Result;
use prost::Message;
use tracing::debug;

use crate::proto::{
    ChatMessagePayload, JoinChannelPayload, LeaveChannelPayload, PacketId, PingPayload,
    PongPayload, ReactionPayload,
};

use super::{Ctx, channel, content, direct_message, e2ee, friends, guild};

pub async fn dispatch<S: crate::net::outbound::MessageSink + Send>(
    ctx: &mut Ctx<'_, S>,
    session_id: &str,
    pid: PacketId,
    payload: &[u8],
    addr: std::net::SocketAddr,
) -> Result<()> {
    match pid {
        PacketId::InviteBind => {
            super::central::handle(ctx, payload).await?;
        }
        PacketId::InviteResult => {
            ctx.outbound
                .send(crate::net::outbound::ServerMessage::Error(
                    crate::proto::ErrorPayload {
                        code: crate::proto::ErrorCode::InvalidPacket as u32,
                        message: "result packets are not commands".into(),
                    },
                ))
                .await?;
        }
        PacketId::DeviceRequest | PacketId::ToDeviceRequest | PacketId::OpaqueBlobRequest => {
            super::phase1::handle(ctx, session_id, pid, payload).await?;
        }
        PacketId::DeviceResult | PacketId::ToDeviceResult | PacketId::OpaqueBlobResult => {
            ctx.outbound
                .send(crate::net::outbound::ServerMessage::Error(
                    crate::proto::ErrorPayload {
                        code: crate::proto::ErrorCode::InvalidPacket as u32,
                        message: "result packets are not commands".into(),
                    },
                ))
                .await?;
        }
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
        PacketId::MediaSessionRequest => {
            crate::media::livekit::handle(ctx, session_id, payload).await?
        }
        PacketId::MediaSessionResult => {
            ctx.outbound
                .send(crate::net::outbound::ServerMessage::Error(
                    crate::proto::ErrorPayload {
                        code: crate::proto::ErrorCode::InvalidPacket as u32,
                        message: "result packets are not commands".into(),
                    },
                ))
                .await?;
        }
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
        PacketId::JoinChannel => {
            let m = JoinChannelPayload::decode(payload)?;
            channel::join(ctx.outbound, session_id, &m.channel_id, ctx.state, addr).await?;
        }
        PacketId::LeaveChannel => {
            let m = LeaveChannelPayload::decode(payload)?;
            channel::leave(ctx.outbound, session_id, &m.channel_id, ctx.state).await?;
        }
        PacketId::ChannelCreate => {
            channel::handle_channel_create(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::ChannelDelete => {
            channel::handle_channel_delete(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::ChannelEdit => {
            channel::handle_channel_edit(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::ChannelList => {
            channel::handle_channel_list(ctx.outbound, session_id, payload, ctx.state).await?;
        }
        PacketId::ChatMessage => {
            let m = ChatMessagePayload::decode(payload)?;
            content::chat::handle(session_id, m, ctx.state).await?;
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
        PacketId::MessageReactionAdd => {
            let m = ReactionPayload::decode(payload)?;
            content::reaction::handle_reaction_add(session_id, m, ctx.state).await?;
        }
        PacketId::MessageReactionRemove => {
            let m = ReactionPayload::decode(payload)?;
            content::reaction::handle_reaction_remove(session_id, m, ctx.state).await?;
        }
        PacketId::MessageEdit => {
            content::message_edit::handle_message_edit(session_id, payload, ctx.state).await?;
        }
        PacketId::MessageDelete => {
            content::message_edit::handle_message_delete(session_id, payload, ctx.state).await?;
        }
        PacketId::TypingStart => {
            content::handle_typing_start(session_id, payload, ctx.state).await?;
        }
        PacketId::ReadReceipt => {
            content::handle_read_receipt(ctx.outbound, session_id, payload, ctx.state).await?;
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
