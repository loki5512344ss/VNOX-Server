use crate::support::{fixture, make_guild, ping, send, stop, user_id};
use vnox_gateway::proto::v5::{
    self, AuditAction, AuditTargetType, client_frame::Body, server_frame::Body as Out,
};

#[tokio::test]
async fn create_invite_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Invites").await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        330,
        Body::CreateInvite(v5::CreateInvite {
            guild_id: guild.clone(),
            max_uses: Some(2),
            expires_in_seconds: Some(60),
        }),
    )
    .await;
    let Some(Out::CreateInviteResult(result)) = frame.body else {
        panic!("expected CreateInviteResult");
    };
    let invite = result.invite.unwrap();
    assert_eq!(invite.guild_id, guild);
    assert!(!invite.code.is_empty());
    assert_eq!(invite.max_uses, Some(2));
    assert_eq!(invite.uses, 0);
    assert!(invite.expires_at.is_some());
    ping(&mut peer, 331).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn accept_invite_pair_echoes_request_id_and_joins_guild() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, "other", "Invited Guild").await;
    let inv = f
        .state
        .storage
        .create_invite(&guild, "other", Some(1), None)
        .await
        .unwrap();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        332,
        Body::AcceptInvite(v5::AcceptInvite {
            code: inv.code.clone(),
        }),
    )
    .await;
    let Some(Out::AcceptInviteResult(result)) = frame.body else {
        panic!("expected AcceptInviteResult");
    };
    assert_eq!(result.guild_id, guild);
    assert_eq!(result.guild_name, "Invited Guild");
    assert!(
        f.state
            .storage
            .list_user_guilds(&user_id())
            .await
            .unwrap()
            .iter()
            .any(|g| g.id == guild)
    );
    ping(&mut peer, 333).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn delete_invite_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Invites").await;
    let inv = f
        .state
        .storage
        .create_invite(&guild, &user_id(), None, None)
        .await
        .unwrap();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        334,
        Body::DeleteInvite(v5::DeleteInvite {
            guild_id: guild.clone(),
            invite_id: inv.id.clone(),
        }),
    )
    .await;
    let Some(Out::DeleteInviteResult(result)) = frame.body else {
        panic!("expected DeleteInviteResult");
    };
    assert_eq!(result.guild_id, guild);
    assert_eq!(result.invite_id, inv.id);
    assert!(
        f.state
            .storage
            .get_invite_by_code(&inv.code)
            .await
            .unwrap()
            .is_none()
    );
    ping(&mut peer, 335).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn get_guild_audit_log_pair_maps_enums_and_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Audit").await;
    f.state
        .storage
        .append_audit_log(
            &guild,
            &user_id(),
            "ROLE_CREATE",
            Some("role-1"),
            Some("role"),
            Some("created"),
        )
        .await
        .unwrap();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        336,
        Body::GetGuildAuditLog(v5::GetGuildAuditLog {
            guild_id: guild.clone(),
            limit: 10,
        }),
    )
    .await;
    let Some(Out::GetGuildAuditLogResult(result)) = frame.body else {
        panic!("expected GetGuildAuditLogResult");
    };
    assert_eq!(result.guild_id, guild);
    let entry = result.entries.first().unwrap();
    assert_eq!(entry.action, AuditAction::RoleCreate as i32);
    assert_eq!(entry.target_type, AuditTargetType::Role as i32);
    assert_eq!(entry.target_id.as_deref(), Some("role-1"));
    assert_eq!(entry.reason.as_deref(), Some("created"));
    ping(&mut peer, 337).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn list_guild_members_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Members").await;
    f.state
        .storage
        .add_guild_member(&guild, "member")
        .await
        .unwrap();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        338,
        Body::ListGuildMembers(v5::ListGuildMembers {
            guild_id: guild.clone(),
        }),
    )
    .await;
    let Some(Out::ListGuildMembersResult(result)) = frame.body else {
        panic!("expected ListGuildMembersResult");
    };
    assert_eq!(result.guild_id, guild);
    assert_eq!(result.members.len(), 2);
    let owner = result
        .members
        .iter()
        .find(|m| m.user_id == user_id())
        .unwrap();
    assert!(owner.is_owner);
    let member = result
        .members
        .iter()
        .find(|m| m.user_id == "member")
        .unwrap();
    assert!(!member.is_owner);
    ping(&mut peer, 339).await;
    stop(task, peer).await;
    f.cleanup().await;
}
