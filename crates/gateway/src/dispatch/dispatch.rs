use anyhow::Result;
use prost::Message;
use tracing::debug;

use crate::proto::{PacketId, PingPayload, PongPayload, v5::client_frame::Body};

use super::{Ctx, content, guild};

pub fn handles_content_v5(body: &Body) -> bool {
    matches!(
        body,
        Body::CreateGuild(_)
            | Body::DeleteGuild(_)
            | Body::ListGuilds(_)
            | Body::JoinGuild(_)
            | Body::LeaveGuild(_)
            | Body::KickGuildMember(_)
            | Body::CreateRole(_)
            | Body::DeleteRole(_)
            | Body::AssignRole(_)
            | Body::UnassignRole(_)
            | Body::ListGuildRoles(_)
            | Body::CreateInvite(_)
            | Body::AcceptInvite(_)
            | Body::DeleteInvite(_)
            | Body::GetGuildAuditLog(_)
            | Body::ListGuildMembers(_)
            | Body::CreateWebhook(_)
            | Body::ListWebhooks(_)
            | Body::RotateWebhook(_)
            | Body::RevokeWebhook(_)
            | Body::ControlMedia(_)
            | Body::UpdateProfile(_)
            | Body::UpdateNodeSettings(_)
            | Body::ManageForum(_)
            | Body::UploadAttachment(_)
            | Body::FetchAttachment(_)
    )
}

pub async fn dispatch_v5<S: crate::net::outbound::MessageSink + Send>(
    ctx: &mut Ctx<'_, S>,
    session_id: &str,
    body: Body,
) -> Result<()> {
    use crate::webhooks::management::Request as WebhookRequest;
    match body {
        Body::CreateGuild(req) => {
            guild::handle_guild_create(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::DeleteGuild(req) => {
            guild::handle_guild_delete(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::ListGuilds(_) => {
            guild::handle_guild_list(ctx.outbound, session_id, ctx.state).await?
        }
        Body::JoinGuild(req) => {
            guild::handle_guild_member_join(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::LeaveGuild(req) => {
            guild::handle_guild_member_leave(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::KickGuildMember(req) => {
            guild::handle_guild_member_kick(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::CreateRole(req) => {
            guild::handle_role_create(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::DeleteRole(req) => {
            guild::handle_role_delete(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::AssignRole(req) => {
            guild::handle_role_assign(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::UnassignRole(req) => {
            guild::handle_role_unassign(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::ListGuildRoles(req) => {
            guild::handle_role_list_fetch(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::CreateInvite(req) => {
            guild::handle_invite_create(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::AcceptInvite(req) => {
            guild::handle_invite_accept(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::DeleteInvite(req) => {
            guild::handle_invite_delete(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::GetGuildAuditLog(req) => {
            guild::handle_audit_log_fetch(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::ListGuildMembers(req) => {
            guild::handle_member_list_fetch(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::CreateWebhook(req) => {
            crate::webhooks::management::handle(ctx, session_id, WebhookRequest::Create(req))
                .await?
        }
        Body::ListWebhooks(req) => {
            crate::webhooks::management::handle(ctx, session_id, WebhookRequest::List(req)).await?
        }
        Body::RotateWebhook(req) => {
            crate::webhooks::management::handle(ctx, session_id, WebhookRequest::Rotate(req))
                .await?
        }
        Body::RevokeWebhook(req) => {
            crate::webhooks::management::handle(ctx, session_id, WebhookRequest::Revoke(req))
                .await?
        }
        Body::ControlMedia(req) => crate::media::handle(ctx, session_id, req).await?,
        Body::UpdateProfile(req) => {
            super::profile::handle(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::UpdateNodeSettings(req) => {
            super::node_settings::handle(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::ManageForum(req) => {
            super::forum::handle(ctx.outbound, session_id, req, ctx.state).await?
        }
        Body::UploadAttachment(req) => {
            content::attachments::handle(
                ctx,
                session_id,
                content::attachments::Request::Upload(req),
            )
            .await?
        }
        Body::FetchAttachment(req) => {
            content::attachments::handle(ctx, session_id, content::attachments::Request::Fetch(req))
                .await?
        }
        other => {
            debug!("unhandled v5 body: {other:?}");
            ctx.outbound
                .send(crate::net::outbound::ServerMessage::ErrorV5(
                    crate::proto::v5::Error {
                        code: crate::proto::v5::ErrorCode::NotSupported as i32,
                        message: "unknown request body".into(),
                        retry_after_ms: 0,
                        protocol_min: 0,
                        protocol_max: 0,
                    },
                ))
                .await?
        }
    }
    Ok(())
}

pub async fn dispatch<S: crate::net::outbound::MessageSink + Send>(
    ctx: &mut Ctx<'_, S>,
    _session_id: &str,
    pid: PacketId,
    payload: &[u8],
    addr: std::net::SocketAddr,
) -> Result<()> {
    match pid {
        PacketId::Ping => {
            let ping = PingPayload::decode(payload)?;
            ctx.outbound
                .send(crate::net::outbound::ServerMessage::Pong(PongPayload {
                    timestamp: ping.timestamp,
                }))
                .await?;
        }
        other => debug!("{addr} unhandled {:?}", other),
    }
    Ok(())
}
