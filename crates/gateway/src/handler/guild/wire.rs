//! Thin conversion between LNEx v5 guild values and the internal permission/audit model.
use crate::proto::v5::{AuditAction, AuditTargetType, Permission};

/// Convert the closed wire permission set to role permission bits.
pub(super) fn permission_bits(permissions: &[i32]) -> u64 {
    let mut bits = 0u64;
    for value in permissions {
        let Ok(permission) = Permission::try_from(*value) else {
            continue;
        };
        bits |= match permission {
            Permission::Unspecified => 0,
            Permission::CreateInvite => 1 << 0,
            Permission::KickMembers => 1 << 1,
            Permission::BanMembers => 1 << 2,
            Permission::ManageChannels => 1 << 3,
            Permission::ManageRoles => 1 << 4,
            Permission::ManageGuild => 1 << 5,
            Permission::MessageSend => 1 << 6,
            Permission::MessageManage => 1 << 7,
            Permission::VoiceSpeak => 1 << 8,
            Permission::VoiceMute => 1 << 9,
            Permission::VoiceDeafen => 1 << 10,
            Permission::ManageWebhooks => 1 << 11,
            Permission::Administrator => 1 << 63,
        };
    }
    bits
}

/// Convert role permission bits to the ordered, closed wire permission set.
pub(super) fn permissions_wire(bits: u64) -> Vec<i32> {
    let mut values = Vec::new();
    for (bit, permission) in [
        (0, Permission::CreateInvite),
        (1, Permission::KickMembers),
        (2, Permission::BanMembers),
        (3, Permission::ManageChannels),
        (4, Permission::ManageRoles),
        (5, Permission::ManageGuild),
        (6, Permission::MessageSend),
        (7, Permission::MessageManage),
        (8, Permission::VoiceSpeak),
        (9, Permission::VoiceMute),
        (10, Permission::VoiceDeafen),
        (11, Permission::ManageWebhooks),
    ] {
        if bits & (1u64 << bit) != 0 {
            values.push(permission as i32);
        }
    }
    if bits & (1u64 << 63) != 0 {
        values.push(Permission::Administrator as i32);
    }
    values
}

pub(super) fn audit_action(value: &str) -> i32 {
    let action = match value {
        "GUILD_DELETE" => AuditAction::GuildDelete,
        "INVITE_CREATE" => AuditAction::InviteCreate,
        "MEMBER_JOIN_INVITE" => AuditAction::MemberJoinInvite,
        "INVITE_DELETE" => AuditAction::InviteDelete,
        "ROLE_ASSIGN" => AuditAction::RoleAssign,
        "ROLE_UNASSIGN" => AuditAction::RoleUnassign,
        "MEMBER_KICK" => AuditAction::MemberKick,
        "ROLE_CREATE" => AuditAction::RoleCreate,
        "ROLE_DELETE" => AuditAction::RoleDelete,
        "central.invite.create" => AuditAction::CentralInviteCreate,
        "central.account.revoke" => AuditAction::CentralAccountRevoke,
        "central.account.admin_grant" => AuditAction::CentralAccountAdminGrant,
        "central.account.admin_revoke" => AuditAction::CentralAccountAdminRevoke,
        _ => AuditAction::Unspecified,
    };
    action as i32
}

pub(super) fn audit_target_type(value: Option<&str>) -> Option<i32> {
    let value = value?.trim();
    let kind = match value {
        "member" => AuditTargetType::Member,
        "invite" => AuditTargetType::Invite,
        "role" => AuditTargetType::Role,
        "user" => AuditTargetType::User,
        "central_account" => AuditTargetType::CentralAccount,
        "central_invite" => AuditTargetType::CentralInvite,
        _ => return None,
    };
    Some(kind as i32)
}
