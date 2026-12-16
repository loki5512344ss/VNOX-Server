#[tokio::test]
async fn removing_voice_role_revokes_existing_udp_membership() {
    use crate::domain::permissions::Permissions;
    use crate::proto::RoleAssignPayload;
    let (mut state, sid) = fixture().await;
    let guild = state
        .storage
        .create_guild("owner", "Private")
        .await
        .unwrap();
    state
        .storage
        .add_guild_member(&guild, "visitor")
        .await
        .unwrap();
    let role = state
        .storage
        .create_role(
            &guild,
            "speaker",
            "#fff",
            Permissions::VOICE_SPEAK.bits(),
            1,
        )
        .await
        .unwrap();
    state
        .storage
        .assign_role(&guild, "visitor", &role)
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
    channels::join(&state.channels, "managed", &sid).await;
    super::super::set_voice_channel(&state, &sid, Some("managed".into())).await;
    let owner = session::create(&state.sessions, "owner".into(), "Owner".into()).await;
    let (tx, mut rx) = tokio::sync::broadcast::channel(8);
    state.voice_member_tx = Some(tx);
    let (mut stream, _peer) = tokio::io::duplex(65536);
    crate::handler::guild::handle_role_unassign(&mut crate::net::outbound::SessionSink::new(&mut stream, &mut 0), &owner.session_id, &to_payload(&RoleAssignPayload {
            guild_id: guild,
            user_id: "visitor".into(),
            role_id: role,
        }), &state)
    .await
    .unwrap();
    assert!(
        session::get(&state.sessions, &sid)
            .await
            .unwrap()
            .voice_channel_id
            .is_none()
    );
    assert!(
        !channels::members(&state.channels, "managed")
            .await
            .contains(&sid)
    );
    let event: serde_json::Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
    assert_eq!(event["type"], "leave");
    assert_eq!(event["session_id"], sid);
}

#[tokio::test]
async fn private_channel_notifications_target_members_and_acknowledge_editor() {
    use crate::proto::v5;
    let (state, owner_sid) = fixture().await;
    let guild = state
        .storage
        .create_guild("visitor", "Private")
        .await
        .unwrap();
    state
        .storage
        .add_guild_member(&guild, "member")
        .await
        .unwrap();
    let member = session::create(&state.sessions, "member".into(), "Member".into()).await;
    let outsider = session::create(&state.sessions, "outsider".into(), "Outsider".into()).await;
    let mut events = state.broadcast.subscribe();
    let (mut stream, _peer) = tokio::io::duplex(65536);
    let creation = v5::CreateChannel {
        channel_id: "private-notification".into(),
        channel_name: "Private name".into(),
        kind: v5::ChannelKind::Text as i32,
        guild_id: Some(guild.clone()),
        ..Default::default()
    };
    crate::handler::channel::handle_channel_create(&mut crate::net::outbound::SessionSink::new(&mut stream, &mut 0), &owner_sid, creation.clone(), &state)
    .await
    .unwrap();
    crate::handler::channel::handle_channel_edit(&mut crate::net::outbound::SessionSink::new(&mut stream, &mut 0), &owner_sid, v5::EditChannel {
            channel_id: creation.channel_id.clone(),
            channel_name: "Renamed privately".into(),
            ..Default::default()
        }, &state)
    .await
    .unwrap();
    crate::handler::channel::handle_channel_delete(&mut crate::net::outbound::SessionSink::new(&mut stream, &mut 0), &owner_sid, v5::DeleteChannel {
            channel_id: creation.channel_id.clone(),
        }, &state)
    .await
    .unwrap();
    let mut notifications = Vec::new();
    while let Ok(event) = events.try_recv() {
        notifications.push(event)
    }
    assert_eq!(notifications.len(), 5);
    assert!(notifications.iter().all(|event|matches!(event.target_session_id.as_deref(),Some(id) if id==owner_sid || id==member.session_id)));
    assert!(
        notifications
            .iter()
            .all(|event| event.target_session_id.as_deref() != Some(&outsider.session_id))
    );
    assert!(
        notifications.iter().any(
            |event| event.target_session_id.as_deref() == Some(&owner_sid)
                && matches!(
                    event_body(&event.data),
                    proto::v5::server_frame::Body::ChannelEditedEvent(_)
                )
        )
    );
    let created_event = ServerMessage::ChannelCreatedEvent(v5::ChannelCreatedEvent {
        channel_id: creation.channel_id.clone(),
        channel_name: creation.channel_name.clone(),
        kind: creation.kind,
        guild_id: creation.guild_id.clone(),
        parent_id: creation.parent_id,
        position: creation.position,
    });
    assert!(
        super::super::may_deliver_metadata(
            &state,
            &member.session_id,
            &created_event
        )
        .await
    );
    state
        .storage
        .remove_guild_member(&guild, "member")
        .await
        .unwrap();
    assert!(
        !super::super::may_deliver_metadata(
            &state,
            &member.session_id,
            &created_event
        )
        .await
    );
}
