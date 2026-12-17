use super::server_round_trip;
use prost::Message;
use vnox_proto::v5::{
    self, AuditAction, AuditTargetType, ForumOperation, MediaAction, Permission, WebhookDirection,
    WebhookProvider, server_frame::Body,
};

#[test]
fn all_content_push_bodies_round_trip_with_zero_request_id() {
    let author = v5::ForumAuthor {
        user_id: "user-1".into(),
        account_id: "account-1".into(),
        nickname: "Nick".into(),
        avatar_url: "/v1/avatars/default-v2/x".into(),
        in_voice: false,
    };
    let topic = v5::ForumTopic {
        topic_id: "topic-1".into(),
        channel_id: "forum-1".into(),
        title: "Title".into(),
        author: Some(author.clone()),
        created_at: 1,
        updated_at: 2,
        reply_count: 0,
    };
    let post = v5::ForumPost {
        topic_id: "topic-1".into(),
        ordinal: 0,
        author: Some(author),
        message: Some(v5::ForumMessage {
            message_id: "message-1".into(),
            channel_id: "forum-1".into(),
            sender_id: "user-1".into(),
            content: "Body".into(),
            timestamp: 2,
            edited: false,
            reply_to: None,
        }),
    };
    let bodies = [
        (
            227,
            Body::UserRoleUpdatedEvent(v5::UserRoleUpdatedEvent {
                user_id: "user-1".into(),
                guild_id: "guild-1".into(),
                color: "#fff".into(),
            }),
        ),
        (
            228,
            Body::VoiceSessionEvent(v5::VoiceSessionEvent {
                route_id: vec![1; 16],
                c2s_key: vec![2; 32],
                s2c_key: vec![3; 32],
                channel_id: "voice-1".into(),
            }),
        ),
        (
            229,
            Body::MediaEvent(v5::MediaEvent {
                action: MediaAction::Answer as i32,
                channel_id: "voice-1".into(),
                share_id: "share-1".into(),
                target_session_id: "session-2".into(),
                body: "v=0".into(),
                mline_index: 1,
                application_audio: true,
                microphone: false,
                sender_session_id: "session-1".into(),
                publisher_user_id: "user-1".into(),
            }),
        ),
        (
            230,
            Body::ProfileUpdatedEvent(v5::ProfileUpdatedEvent {
                user_id: "user-1".into(),
                account_id: "account-1".into(),
                nickname: "Nick".into(),
                avatar_url: "/v1/avatars/default-v2/x".into(),
                issued_at: 3,
            }),
        ),
        (
            231,
            Body::NodeSettingsUpdatedEvent(v5::NodeSettingsUpdatedEvent {
                display_name: "Node".into(),
                description: "Description".into(),
            }),
        ),
        (
            232,
            Body::ForumChangedEvent(v5::ForumChangedEvent {
                channel_id: "forum-1".into(),
                topic: Some(topic),
                post: Some(post),
            }),
        ),
    ];
    assert_eq!(bodies.len(), 6);
    for (tag, body) in bodies {
        let frame = vnox_proto::v5::ServerFrame {
            request_id: 0,
            body: Some(body),
        };
        let bytes = frame.encode_to_vec();
        assert_eq!(
            vnox_proto::v5::ServerFrame::decode(bytes.as_slice()).unwrap(),
            frame,
            "push tag {tag}"
        );
        server_round_trip(0, frame.body.unwrap());
    }
}

#[test]
fn content_enums_have_stable_numbers() {
    let permissions = [
        (Permission::Unspecified, 0),
        (Permission::CreateInvite, 1),
        (Permission::KickMembers, 2),
        (Permission::BanMembers, 3),
        (Permission::ManageChannels, 4),
        (Permission::ManageRoles, 5),
        (Permission::ManageGuild, 6),
        (Permission::MessageSend, 7),
        (Permission::MessageManage, 8),
        (Permission::VoiceSpeak, 9),
        (Permission::VoiceMute, 10),
        (Permission::VoiceDeafen, 11),
        (Permission::ManageWebhooks, 12),
        (Permission::Administrator, 13),
    ];
    for (value, number) in permissions {
        assert_eq!(value as i32, number);
    }
    let audits = [
        (AuditAction::Unspecified, 0),
        (AuditAction::GuildDelete, 1),
        (AuditAction::InviteCreate, 2),
        (AuditAction::MemberJoinInvite, 3),
        (AuditAction::InviteDelete, 4),
        (AuditAction::RoleAssign, 5),
        (AuditAction::RoleUnassign, 6),
        (AuditAction::MemberKick, 7),
        (AuditAction::RoleCreate, 8),
        (AuditAction::RoleDelete, 9),
        (AuditAction::CentralInviteCreate, 10),
        (AuditAction::CentralAccountRevoke, 11),
        (AuditAction::CentralAccountAdminGrant, 12),
        (AuditAction::CentralAccountAdminRevoke, 13),
    ];
    for (value, number) in audits {
        assert_eq!(value as i32, number);
    }
    let targets = [
        (AuditTargetType::Unspecified, 0),
        (AuditTargetType::Member, 1),
        (AuditTargetType::Invite, 2),
        (AuditTargetType::Role, 3),
        (AuditTargetType::User, 4),
        (AuditTargetType::CentralAccount, 5),
        (AuditTargetType::CentralInvite, 6),
    ];
    for (value, number) in targets {
        assert_eq!(value as i32, number);
    }
    let directions = [
        (WebhookDirection::Unspecified, 0),
        (WebhookDirection::Incoming, 1),
        (WebhookDirection::Outgoing, 2),
    ];
    for (value, number) in directions {
        assert_eq!(value as i32, number);
    }
    let providers = [
        (WebhookProvider::Unspecified, 0),
        (WebhookProvider::Generic, 1),
        (WebhookProvider::Github, 2),
    ];
    for (value, number) in providers {
        assert_eq!(value as i32, number);
    }
    let media = [
        (MediaAction::Unspecified, 0),
        (MediaAction::Start, 1),
        (MediaAction::Stop, 2),
        (MediaAction::Watch, 3),
        (MediaAction::Unwatch, 4),
        (MediaAction::Offer, 5),
        (MediaAction::Answer, 6),
        (MediaAction::Ice, 7),
    ];
    for (value, number) in media {
        assert_eq!(value as i32, number);
    }
    let forums = [
        (ForumOperation::Unspecified, 0),
        (ForumOperation::List, 1),
        (ForumOperation::Create, 2),
        (ForumOperation::Open, 3),
        (ForumOperation::Reply, 4),
    ];
    for (value, number) in forums {
        assert_eq!(value as i32, number);
    }
    assert!(Permission::try_from(99).is_err());
}
