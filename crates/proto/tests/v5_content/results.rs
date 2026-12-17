use super::server_round_trip;
use vnox_proto::v5::{
    self, AuditAction, AuditTargetType, ForumOperation, Permission, WebhookDirection,
    WebhookProvider, server_frame::Body,
};

fn guild() -> v5::GuildInfo {
    v5::GuildInfo {
        id: "guild-1".into(),
        owner_id: "user-1".into(),
        name: "Guild".into(),
        member_count: 2,
        created_at: 10,
    }
}

#[test]
fn all_content_response_bodies_round_trip_in_server_frame() {
    let role = v5::RoleInfo {
        id: "role-1".into(),
        guild_id: "guild-1".into(),
        name: "Role".into(),
        color: "#fff".into(),
        permissions: vec![Permission::VoiceSpeak as i32],
        position: 1,
    };
    let topic = v5::ForumTopic {
        topic_id: "topic-1".into(),
        channel_id: "forum-1".into(),
        title: "Title".into(),
        author: Some(v5::ForumAuthor {
            user_id: "user-1".into(),
            account_id: "account-1".into(),
            nickname: "Nick".into(),
            avatar_url: "/v1/avatars/default-v2/x".into(),
            in_voice: true,
        }),
        created_at: 10,
        updated_at: 20,
        reply_count: 1,
    };
    let post = v5::ForumPost {
        topic_id: "topic-1".into(),
        ordinal: 1,
        author: Some(v5::ForumAuthor {
            user_id: "user-2".into(),
            account_id: "account-2".into(),
            nickname: "Other".into(),
            avatar_url: "/v1/avatars/default-v2/y".into(),
            in_voice: false,
        }),
        message: Some(v5::ForumMessage {
            message_id: "message-1".into(),
            channel_id: "forum-1".into(),
            sender_id: "user-2".into(),
            content: "Body".into(),
            timestamp: 21,
            edited: true,
            reply_to: Some("message-0".into()),
        }),
    };
    let hook = v5::WebhookInfo {
        id: "hook-1".into(),
        channel_id: "channel-1".into(),
        name: "Hook".into(),
        direction: WebhookDirection::Outgoing as i32,
        provider: WebhookProvider::Generic as i32,
        endpoint: "https://example.com/hook".into(),
        created_at: 30,
        revoked: false,
        suspended_reason: String::new(),
    };
    let bodies = [
        (
            200,
            Body::CreateGuildResult(v5::CreateGuildResult {
                guild: Some(guild()),
            }),
        ),
        (
            201,
            Body::DeleteGuildResult(v5::DeleteGuildResult {
                guild_id: "guild-1".into(),
            }),
        ),
        (
            202,
            Body::ListGuildsResult(v5::ListGuildsResult {
                guilds: vec![guild()],
            }),
        ),
        (
            203,
            Body::JoinGuildResult(v5::JoinGuildResult {
                guild_id: "guild-1".into(),
            }),
        ),
        (
            204,
            Body::LeaveGuildResult(v5::LeaveGuildResult {
                guild_id: "guild-1".into(),
                user_id: "user-1".into(),
            }),
        ),
        (
            205,
            Body::KickGuildMemberResult(v5::KickGuildMemberResult {
                guild_id: "guild-1".into(),
                user_id: "user-2".into(),
            }),
        ),
        (
            206,
            Body::CreateRoleResult(v5::CreateRoleResult {
                id: "role-1".into(),
                guild_id: "guild-1".into(),
                name: "Role".into(),
                color: Some("#fff".into()),
                permissions: vec![Permission::ManageRoles as i32],
            }),
        ),
        (
            207,
            Body::DeleteRoleResult(v5::DeleteRoleResult {
                guild_id: "guild-1".into(),
                role_id: "role-1".into(),
            }),
        ),
        (
            208,
            Body::AssignRoleResult(v5::AssignRoleResult {
                guild_id: "guild-1".into(),
                user_id: "user-2".into(),
                role_id: "role-1".into(),
            }),
        ),
        (
            209,
            Body::UnassignRoleResult(v5::UnassignRoleResult {
                guild_id: "guild-1".into(),
                user_id: "user-2".into(),
                role_id: "role-1".into(),
            }),
        ),
        (
            210,
            Body::ListGuildRolesResult(v5::ListGuildRolesResult {
                guild_id: "guild-1".into(),
                roles: vec![role],
            }),
        ),
        (
            211,
            Body::CreateInviteResult(v5::CreateInviteResult {
                invite: Some(v5::InviteInfo {
                    id: "invite-1".into(),
                    guild_id: "guild-1".into(),
                    guild_name: "Guild".into(),
                    code: "code-1".into(),
                    creator_id: "user-1".into(),
                    max_uses: Some(5),
                    uses: 1,
                    expires_at: Some(40),
                    created_at: 30,
                }),
            }),
        ),
        (
            212,
            Body::AcceptInviteResult(v5::AcceptInviteResult {
                code: String::new(),
                guild_id: "guild-1".into(),
                guild_name: "Guild".into(),
            }),
        ),
        (
            213,
            Body::DeleteInviteResult(v5::DeleteInviteResult {
                guild_id: "guild-1".into(),
                invite_id: "invite-1".into(),
            }),
        ),
        (
            214,
            Body::GetGuildAuditLogResult(v5::GetGuildAuditLogResult {
                guild_id: "guild-1".into(),
                entries: vec![v5::AuditLogEntry {
                    id: "entry-1".into(),
                    guild_id: "guild-1".into(),
                    actor_id: "user-1".into(),
                    action: AuditAction::RoleCreate as i32,
                    target_id: Some("role-1".into()),
                    target_type: AuditTargetType::Role as i32,
                    reason: Some("created".into()),
                    created_at: 50,
                }],
            }),
        ),
        (
            215,
            Body::ListGuildMembersResult(v5::ListGuildMembersResult {
                guild_id: "guild-1".into(),
                members: vec![v5::GuildMemberInfo {
                    user_id: "user-1".into(),
                    nickname: "Nick".into(),
                    joined_at: 10,
                    role_color: "#fff".into(),
                    role_name: "Role".into(),
                    is_owner: true,
                }],
            }),
        ),
        (
            216,
            Body::CreateWebhookResult(v5::CreateWebhookResult {
                hook: Some(hook.clone()),
                secret: "secret".into(),
            }),
        ),
        (
            217,
            Body::ListWebhooksResult(v5::ListWebhooksResult {
                hooks: vec![hook.clone()],
            }),
        ),
        (
            218,
            Body::RotateWebhookResult(v5::RotateWebhookResult {
                hook: Some(hook.clone()),
                secret: "rotated".into(),
            }),
        ),
        (
            219,
            Body::RevokeWebhookResult(v5::RevokeWebhookResult { hook: Some(hook) }),
        ),
        (220, Body::ControlMediaResult(v5::ControlMediaResult {})),
        (221, Body::UpdateProfileResult(v5::UpdateProfileResult {})),
        (
            222,
            Body::UpdateNodeSettingsResult(v5::UpdateNodeSettingsResult {
                display_name: "Node".into(),
                description: "Description".into(),
            }),
        ),
        (
            223,
            Body::ManageForumResult(v5::ManageForumResult {
                operation: ForumOperation::Open as i32,
                channel_id: "forum-1".into(),
                topic_id: "topic-1".into(),
                topics: vec![topic],
                posts: vec![post],
                has_more: true,
            }),
        ),
        (
            224,
            Body::UploadAttachmentResult(v5::UploadAttachmentResult {
                channel_id: "channel-1".into(),
                attachment_id: "attachment-1".into(),
                mime: "image/png".into(),
            }),
        ),
        (
            225,
            Body::FetchAttachmentResult(v5::FetchAttachmentResult {
                channel_id: "channel-1".into(),
                attachment_id: "attachment-1".into(),
                mime: "image/png".into(),
                data: vec![1, 2, 3],
            }),
        ),
        (
            226,
            Body::Disconnect(v5::Disconnect {
                reason: "closing".into(),
            }),
        ),
    ];
    assert_eq!(bodies.len(), 27);
    for (tag, body) in bodies {
        server_round_trip(u64::try_from(tag).unwrap(), body);
    }
}
