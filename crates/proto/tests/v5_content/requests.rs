use super::client_round_trip;
use vnox_proto::v5::{
    self, AuditAction, ForumOperation, MediaAction, Permission, WebhookDirection, WebhookProvider,
    client_frame::Body,
};

#[test]
fn all_content_request_bodies_round_trip_in_client_frame() {
    let bodies = [
        (
            200,
            Body::CreateGuild(v5::CreateGuild {
                name: "Guild".into(),
            }),
        ),
        (
            201,
            Body::DeleteGuild(v5::DeleteGuild {
                guild_id: "guild-1".into(),
            }),
        ),
        (202, Body::ListGuilds(v5::ListGuilds {})),
        (
            203,
            Body::JoinGuild(v5::JoinGuild {
                guild_id: "guild-1".into(),
            }),
        ),
        (
            204,
            Body::LeaveGuild(v5::LeaveGuild {
                guild_id: "guild-1".into(),
                user_id: "user-1".into(),
            }),
        ),
        (
            205,
            Body::KickGuildMember(v5::KickGuildMember {
                guild_id: "guild-1".into(),
                user_id: "user-2".into(),
            }),
        ),
        (
            206,
            Body::CreateRole(v5::CreateRole {
                guild_id: "guild-1".into(),
                name: "Role".into(),
                color: Some("#ffffff".into()),
                permissions: vec![
                    Permission::MessageSend as i32,
                    Permission::VoiceSpeak as i32,
                ],
            }),
        ),
        (
            207,
            Body::DeleteRole(v5::DeleteRole {
                guild_id: "guild-1".into(),
                role_id: "role-1".into(),
            }),
        ),
        (
            208,
            Body::AssignRole(v5::AssignRole {
                guild_id: "guild-1".into(),
                user_id: "user-2".into(),
                role_id: "role-1".into(),
            }),
        ),
        (
            209,
            Body::UnassignRole(v5::UnassignRole {
                guild_id: "guild-1".into(),
                user_id: "user-2".into(),
                role_id: "role-1".into(),
            }),
        ),
        (
            210,
            Body::ListGuildRoles(v5::ListGuildRoles {
                guild_id: "guild-1".into(),
            }),
        ),
        (
            211,
            Body::CreateInvite(v5::CreateInvite {
                guild_id: "guild-1".into(),
                max_uses: Some(5),
                expires_in_seconds: Some(60),
            }),
        ),
        (
            212,
            Body::AcceptInvite(v5::AcceptInvite {
                code: "code-1".into(),
            }),
        ),
        (
            213,
            Body::DeleteInvite(v5::DeleteInvite {
                guild_id: "guild-1".into(),
                invite_id: "invite-1".into(),
            }),
        ),
        (
            214,
            Body::GetGuildAuditLog(v5::GetGuildAuditLog {
                guild_id: "guild-1".into(),
                limit: 10,
            }),
        ),
        (
            215,
            Body::ListGuildMembers(v5::ListGuildMembers {
                guild_id: "guild-1".into(),
            }),
        ),
        (
            216,
            Body::CreateWebhook(v5::CreateWebhook {
                channel_id: "channel-1".into(),
                name: "Hook".into(),
                direction: WebhookDirection::Incoming as i32,
                provider: WebhookProvider::Github as i32,
                endpoint: "https://example.com/hook".into(),
            }),
        ),
        (
            217,
            Body::ListWebhooks(v5::ListWebhooks {
                channel_id: "channel-1".into(),
            }),
        ),
        (
            218,
            Body::RotateWebhook(v5::RotateWebhook {
                id: "hook-1".into(),
            }),
        ),
        (
            219,
            Body::RevokeWebhook(v5::RevokeWebhook {
                id: "hook-1".into(),
            }),
        ),
        (
            220,
            Body::ControlMedia(v5::ControlMedia {
                action: MediaAction::Offer as i32,
                channel_id: "voice-1".into(),
                share_id: "share-1".into(),
                target_session_id: "session-2".into(),
                body: "v=0".into(),
                mline_index: 1,
                application_audio: true,
                microphone: true,
            }),
        ),
        (
            221,
            Body::UpdateProfile(v5::UpdateProfile {
                account_proof: vec![1, 2, 3],
            }),
        ),
        (
            222,
            Body::UpdateNodeSettings(v5::UpdateNodeSettings {
                update: true,
                display_name: "Node".into(),
                description: "Description".into(),
            }),
        ),
        (
            223,
            Body::ManageForum(v5::ManageForum {
                operation: ForumOperation::Create as i32,
                channel_id: "forum-1".into(),
                topic_id: "topic-1".into(),
                title: "Title".into(),
                content: "Body".into(),
                offset: 0,
                limit: 20,
                message_id: "message-1".into(),
            }),
        ),
        (
            224,
            Body::UploadAttachment(v5::UploadAttachment {
                channel_id: "channel-1".into(),
                data: vec![4, 5, 6],
            }),
        ),
        (
            225,
            Body::FetchAttachment(v5::FetchAttachment {
                channel_id: "channel-1".into(),
                attachment_id: "attachment-1".into(),
            }),
        ),
        (
            226,
            Body::Disconnect(v5::Disconnect {
                reason: "bye".into(),
            }),
        ),
    ];
    assert_eq!(bodies.len(), 27);
    for (tag, body) in bodies {
        client_round_trip(tag, body);
    }
}

#[test]
fn audit_and_media_action_values_are_stable() {
    assert_eq!(AuditAction::GuildDelete as i32, 1);
    assert_eq!(AuditAction::CentralAccountAdminRevoke as i32, 13);
}
