#[tokio::test]
async fn node_administration_never_bypasses_another_guilds_channel_permissions() {
    let (state, admin, _second, _other, dir) = fixture().await;
    let guild = state
        .storage
        .create_guild("guild-owner-device", "Private guild")
        .await
        .unwrap();
    channels::create(
        &state.channels,
        "private",
        "Private",
        channels::ChannelKind::Text,
        Some(guild.clone()),
    )
    .await;
    state
        .storage
        .create_channel("private", "Private", "text", Some(&guild))
        .await
        .unwrap();
    deny(
        request(
            &state,
            &admin,
            PacketId::ChannelCreate,
            create("private-new", Some(guild.clone())),
        )
        .await,
    );
    let collision = request(
        &state,
        &admin,
        PacketId::ChannelCreate,
        create("private", None),
    )
    .await
    .unwrap();
    assert_eq!(collision.0.packet_id, PacketId::Error as u16);
    assert_eq!(
        channels::get_channel(&state.channels, "private")
            .await
            .unwrap()
            .guild_id,
        Some(guild.clone())
    );
    assert_eq!(
        state
            .storage
            .list_channels()
            .await
            .unwrap()
            .into_iter()
            .find(|channel| channel.id == "private")
            .unwrap()
            .guild_id,
        Some(guild.clone())
    );

    deny(
        request(
            &state,
            &admin,
            PacketId::ChannelEdit,
            to_payload(&proto::ChannelEdit {
                channel_id: "private".into(),
                channel_name: "Stolen".into(),
                ..Default::default()
            }),
        )
        .await,
    );
    deny(
        request(
            &state,
            &admin,
            PacketId::ChannelDelete,
            to_payload(&proto::ChannelDelete {
                channel_id: "private".into(),
            }),
        )
        .await,
    );
    assert_eq!(
        channels::get_channel(&state.channels, "private")
            .await
            .unwrap()
            .name,
        "Private"
    );
    let owner = session::create(&state.sessions, "guild-owner-device".into(), "Owner".into()).await;
    request(
        &state,
        &owner.session_id,
        PacketId::ChannelEdit,
        to_payload(&proto::ChannelEdit {
            channel_id: "private".into(),
            channel_name: "Owner edit".into(),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(
        channels::get_channel(&state.channels, "private")
            .await
            .unwrap()
            .name,
        "Owner edit"
    );
    drop(state);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn global_created_renamed_and_deleted_channels_survive_fresh_storage_bootstrap() {
    let (state, admin, _second, other, dir) = fixture().await;
    request(
        &state,
        &admin,
        PacketId::ChannelCreate,
        create("persistent-global", None),
    )
    .await;
    request(
        &state,
        &admin,
        PacketId::ChannelCreate,
        create("deleted-global", None),
    )
    .await;
    request(
        &state,
        &admin,
        PacketId::ChannelDelete,
        to_payload(&proto::ChannelDelete {
            channel_id: "deleted-global".into(),
        }),
    )
    .await;
    request(
        &state,
        &admin,
        PacketId::ChannelEdit,
        to_payload(&proto::ChannelEdit {
            channel_id: "persistent-global".into(),
            channel_name: "Saved name".into(),
            ..Default::default()
        }),
    )
    .await;
    request(
        &state,
        &admin,
        PacketId::ChannelEdit,
        to_payload(&proto::ChannelEdit {
            channel_id: "general".into(),
            channel_name: "Saved bootstrap name".into(),
            ..Default::default()
        }),
    )
    .await;
    let (mut stream, _peer) = tokio::io::duplex(65536);
    super::join(&mut crate::net::outbound::SessionSink::new(&mut stream, &mut 0), &other, "persistent-global", &state, "127.0.0.1:1".parse().unwrap())
    .await
    .unwrap();
    assert_eq!(
        state.sessions.read().await[&other].channel_id.as_deref(),
        Some("persistent-global")
    );
    drop(state);
    let restarted = Storage::connect_sqlite(dir.join("node.sqlite").to_str().unwrap())
        .await
        .unwrap();
    let cache = channels::new_store();
    restarted.load_channels_to_cache(&cache).await.unwrap();
    let global = channels::get_channel(&cache, "persistent-global")
        .await
        .unwrap();
    assert_eq!(global.name, "Saved name");
    assert_eq!(global.kind, channels::ChannelKind::Text);
    assert_eq!(global.guild_id, None);
    assert!(global.members.is_empty());
    assert!(
        channels::get_channel(&cache, "deleted-global")
            .await
            .is_none()
    );
    assert_eq!(
        channels::get_channel(&cache, "general").await.unwrap().name,
        "Saved bootstrap name"
    );
    assert!(channels::get_channel(&cache, "voice").await.is_some());
    drop(restarted);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn global_create_notification_precedes_delete_even_when_creator_socket_is_blocked() {
    let (state, admin, _second, _other, dir) = fixture().await;
    let mut events = state.broadcast.subscribe();
    let (mut socket, mut client) = tokio::io::duplex(1);
    let shared = state.clone();
    let actor = admin.clone();
    let task = tokio::spawn(async move {
        super::handle_channel_create(&mut crate::net::outbound::SessionSink::new(&mut socket, &mut 0), &actor, &create("ordered-global", None), &shared)
        .await
    });
    let created = tokio::time::timeout(std::time::Duration::from_secs(10), events.recv())
        .await
        .unwrap()
        .unwrap();
    let (packet, _) = event_packet(&created.data);
    assert_eq!(packet, PacketId::ChannelCreate);
    assert!(
        !task.is_finished(),
        "creator socket intentionally blocked before its response"
    );
    request(
        &state,
        &admin,
        PacketId::ChannelDelete,
        to_payload(&proto::ChannelDelete {
            channel_id: "ordered-global".into(),
        }),
    )
    .await;
    let deleted = events.try_recv().unwrap();
    let (packet, _) = event_packet(&deleted.data);
    assert_eq!(packet, PacketId::ChannelDelete);
    crate::net::io::read_packet(&mut client).await.unwrap();
    task.await.unwrap().unwrap();
    assert!(
        events.try_recv().is_err(),
        "no late create event can recreate a deleted sidebar row"
    );
    assert!(
        channels::get_channel(&state.channels, "ordered-global")
            .await
            .is_none()
    );
    drop(state);
    std::fs::remove_dir_all(dir).unwrap();
}
use super::State;
use crate::domain::storage::ChannelCache;
fn event_packet(message: &crate::net::outbound::ServerMessage) -> (PacketId, Vec<u8>) {
    let encoded = crate::net::outbound::encode(message, 0);
    let frame = proto::v5::ServerFrame::decode(&encoded[4..]).unwrap();
    let Some(proto::v5::server_frame::Body::Legacy(legacy)) = frame.body else {
        panic!("expected Legacy frame");
    };
    (
        PacketId::from_u16(u16::try_from(legacy.packet_id).unwrap()).unwrap(),
        legacy.payload,
    )
}
