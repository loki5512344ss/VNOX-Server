use crate::support::{fixture, make_guild, make_role, ping, send, stop, user_id};
use vnox_gateway::proto::v5::{self, Permission, client_frame::Body, server_frame::Body as Out};

#[tokio::test]
async fn create_role_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Roles").await;
    let permissions = vec![
        Permission::MessageSend as i32,
        Permission::VoiceSpeak as i32,
    ];
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        313,
        Body::CreateRole(v5::CreateRole {
            guild_id: guild.clone(),
            name: "Speaker".into(),
            color: Some("#abcdef".into()),
            permissions: permissions.clone(),
        }),
    )
    .await;
    let Some(Out::CreateRoleResult(result)) = frame.body else {
        panic!("expected CreateRoleResult");
    };
    assert!(!result.id.is_empty());
    assert_eq!(result.guild_id, guild);
    assert_eq!(result.name, "Speaker");
    assert_eq!(result.color.as_deref(), Some("#abcdef"));
    assert_eq!(result.permissions, permissions);
    ping(&mut peer, 314).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn delete_role_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Roles").await;
    let role = make_role(&f, &guild, "Temp", 1).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        315,
        Body::DeleteRole(v5::DeleteRole {
            guild_id: guild.clone(),
            role_id: role.clone(),
        }),
    )
    .await;
    let Some(Out::DeleteRoleResult(result)) = frame.body else {
        panic!("expected DeleteRoleResult");
    };
    assert_eq!(result.guild_id, guild);
    assert_eq!(result.role_id, role);
    assert!(
        !f.state
            .storage
            .list_guild_roles(&guild)
            .await
            .unwrap()
            .iter()
            .any(|r| r.id == role)
    );
    ping(&mut peer, 316).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn assign_and_unassign_role_pairs_echo_request_ids() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Assign").await;
    f.state
        .storage
        .add_guild_member(&guild, "target")
        .await
        .unwrap();
    let role = make_role(&f, &guild, "Speaker", 1 << 8).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        317,
        Body::AssignRole(v5::AssignRole {
            guild_id: guild.clone(),
            user_id: "target".into(),
            role_id: role.clone(),
        }),
    )
    .await;
    let Some(Out::AssignRoleResult(result)) = frame.body else {
        panic!("expected AssignRoleResult");
    };
    assert_eq!(result.role_id, role);
    assert_eq!(
        f.state
            .storage
            .get_user_role_perms(&guild, "target")
            .await
            .unwrap(),
        vec![1 << 8]
    );
    let frame = send(
        &mut peer,
        318,
        Body::UnassignRole(v5::UnassignRole {
            guild_id: guild.clone(),
            user_id: "target".into(),
            role_id: role.clone(),
        }),
    )
    .await;
    let Some(Out::UnassignRoleResult(result)) = frame.body else {
        panic!("expected UnassignRoleResult");
    };
    assert_eq!(result.guild_id, guild);
    assert_eq!(result.user_id, "target");
    assert_eq!(result.role_id, role);
    assert!(
        f.state
            .storage
            .get_user_role_perms(&guild, "target")
            .await
            .unwrap()
            .is_empty()
    );
    ping(&mut peer, 319).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn list_guild_roles_pair_echoes_request_id_and_permissions() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Roles").await;
    let role = make_role(&f, &guild, "Voice", 1 << 8).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        320,
        Body::ListGuildRoles(v5::ListGuildRoles {
            guild_id: guild.clone(),
        }),
    )
    .await;
    let Some(Out::ListGuildRolesResult(result)) = frame.body else {
        panic!("expected ListGuildRolesResult");
    };
    assert_eq!(result.guild_id, guild);
    let info = result.roles.iter().find(|r| r.id == role).unwrap();
    assert_eq!(info.name, "Voice");
    assert!(info.permissions.contains(&(Permission::VoiceSpeak as i32)));
    ping(&mut peer, 321).await;
    stop(task, peer).await;
    f.cleanup().await;
}
