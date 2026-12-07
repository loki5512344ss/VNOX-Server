#[tokio::test]
async fn channel_mutations_require_guild_authority_and_deletion_revokes_voice_credentials() {
    use crate::proto::{ChannelDeletePayload, ChannelEditPayload};
    let (mut state, sid) = fixture().await;
    let guild = state
        .storage
        .create_guild("owner", "Private")
        .await
        .unwrap();
    channels::create(
        &state.channels,
        "managed",
        "Managed",
        channels::ChannelKind::Voice,
        Some(guild.clone()),
    )
    .await;
    state
        .storage
        .create_channel("managed", "Managed", "voice", Some(&guild))
        .await
        .unwrap();
    let (mut stream, _peer) = tokio::io::duplex(65536);
    crate::handler::channel::handle_channel_edit(
        &mut stream,
        &mut 0,
        &sid,
        &to_payload(&ChannelEditPayload {
            channel_id: "managed".into(),
            channel_name: "stolen".into(),
            ..Default::default()
        }),
        &state,
    )
    .await
    .unwrap();
    assert_eq!(
        channels::get_channel(&state.channels, "managed")
            .await
            .unwrap()
            .name,
        "Managed"
    );
    crate::handler::channel::handle_channel_delete(
        &mut stream,
        &mut 0,
        &sid,
        &to_payload(&ChannelDeletePayload {
            channel_id: "managed".into(),
        }),
        &state,
    )
    .await
    .unwrap();
    assert!(
        channels::get_channel(&state.channels, "managed")
            .await
            .is_some()
    );
    assert!(
        !super::super::may_manage(&state, "owner", None)
            .await
            .unwrap()
    );
    let owner = session::create(&state.sessions, "owner".into(), "Owner".into()).await;
    channels::join(&state.channels, "managed", &owner.session_id).await;
    super::super::set_voice_channel(&state, &owner.session_id, Some("managed".into())).await;
    let (tx, mut rx) = tokio::sync::broadcast::channel(8);
    state.voice_member_tx = Some(tx);
    crate::handler::channel::handle_channel_delete(
        &mut stream,
        &mut 0,
        &owner.session_id,
        &to_payload(&ChannelDeletePayload {
            channel_id: "managed".into(),
        }),
        &state,
    )
    .await
    .unwrap();
    assert!(
        channels::get_channel(&state.channels, "managed")
            .await
            .is_none()
    );
    assert!(
        session::get(&state.sessions, &owner.session_id)
            .await
            .unwrap()
            .voice_channel_id
            .is_none()
    );
    let event: serde_json::Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
    assert_eq!(event["type"], "leave");
    assert_eq!(event["session_id"], owner.session_id);
}

#[tokio::test]
async fn guild_role_handlers_reject_cross_guild_targets_and_privilege_escalation() {
    use crate::domain::permissions::Permissions;
    use crate::proto::{RoleAssignPayload, RoleDeletePayload};
    let (state, sid) = fixture().await;
    let guild = state
        .storage
        .create_guild("visitor", "Owned")
        .await
        .unwrap();
    let other = state
        .storage
        .create_guild("elsewhere", "Other")
        .await
        .unwrap();
    let foreign = state
        .storage
        .create_role(
            &other,
            "foreign",
            "#fff",
            Permissions::ADMINISTRATOR.bits(),
            1,
        )
        .await
        .unwrap();
    let (mut stream, _peer) = tokio::io::duplex(65536);
    crate::handler::guild::handle_role_assign(
        &mut stream,
        &mut 0,
        &sid,
        &to_payload(&RoleAssignPayload {
            guild_id: guild.clone(),
            user_id: "visitor".into(),
            role_id: foreign.clone(),
        }),
        &state,
    )
    .await
    .unwrap();
    crate::handler::guild::handle_role_delete(
        &mut stream,
        &mut 0,
        &sid,
        &to_payload(&RoleDeletePayload {
            guild_id: guild.clone(),
            role_id: foreign.clone(),
        }),
        &state,
    )
    .await
    .unwrap();
    assert!(
        state
            .storage
            .list_guild_roles(&other)
            .await
            .unwrap()
            .iter()
            .any(|r| r.id == foreign)
    );
    let otherguild = state
        .storage
        .create_guild("owner", "Managed")
        .await
        .unwrap();
    state
        .storage
        .add_guild_member(&otherguild, "visitor")
        .await
        .unwrap();
    let manager = state
        .storage
        .create_role(
            &otherguild,
            "manager",
            "#fff",
            Permissions::MANAGE_ROLES.bits(),
            1,
        )
        .await
        .unwrap();
    state
        .storage
        .assign_role(&otherguild, "visitor", &manager)
        .await
        .unwrap();
    let powerful = state
        .storage
        .create_role(
            &otherguild,
            "admin",
            "#fff",
            Permissions::ADMINISTRATOR.bits(),
            2,
        )
        .await
        .unwrap();
    crate::handler::guild::handle_role_assign(
        &mut stream,
        &mut 0,
        &sid,
        &to_payload(&RoleAssignPayload {
            guild_id: otherguild.clone(),
            user_id: "visitor".into(),
            role_id: powerful,
        }),
        &state,
    )
    .await
    .unwrap();
    let actual = Permissions::from_role_perms(
        &state
            .storage
            .get_user_role_perms(&otherguild, "visitor")
            .await
            .unwrap(),
    );
    assert!(!actual.contains(Permissions::ADMINISTRATOR));
}