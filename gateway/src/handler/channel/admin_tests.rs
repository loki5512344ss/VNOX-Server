use crate::{
    domain::{channels, config, session, storage::Storage},
    handler::{Ctx, dispatch},
    proto::{self, PacketId, to_payload},
};
use prost::Message;
use std::sync::{Arc, atomic::AtomicUsize};

pub(super) async fn fixture() -> (State, String, String, String, std::path::PathBuf) {
    let directory = std::env::temp_dir().join(format!("vnox-node-admin-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&directory).unwrap();
    let storage = Storage::connect_sqlite(directory.join("node.sqlite").to_str().unwrap())
        .await
        .unwrap();
    let mut config: config::Config =
        toml::from_str(include_str!("../../../../dev/config.toml")).unwrap();
    let account = uuid::Uuid::new_v4().to_string();
    config.gateway.admin_account_ids = vec![account.clone()];
    config.gateway.validate_admin_accounts().unwrap();
    let identity = crate::bootstrap::server_identity::ServerIdentity::load_or_generate(
        &directory.join("identity"),
    )
    .unwrap();
    let (broadcast, _) = tokio::sync::broadcast::channel(64);
    let state = State::new(
        session::new_store(),
        channels::new_store(),
        Arc::new(storage),
        Arc::new(config),
        Arc::new(identity),
        broadcast,
        crate::admin::metrics::Metrics::new(),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        None,
    );
    let admin = session::create(&state.sessions, hex::encode([9; 32]), "Admin".into()).await;
    let second = session::create(
        &state.sessions,
        hex::encode([10; 32]),
        "Other device".into(),
    )
    .await;
    // Exactly the same device key admitted under a DIFFERENT account must not inherit role.
    let other = session::create(&state.sessions, admin.user_id.clone(), "Admin".into()).await;
    state
        .sessions
        .write()
        .await
        .get_mut(&admin.session_id)
        .unwrap()
        .account_id = account.clone();
    state
        .sessions
        .write()
        .await
        .get_mut(&second.session_id)
        .unwrap()
        .account_id = account;
    state
        .sessions
        .write()
        .await
        .get_mut(&other.session_id)
        .unwrap()
        .account_id = uuid::Uuid::new_v4().to_string();
    (
        state,
        admin.session_id,
        second.session_id,
        other.session_id,
        directory,
    )
}
pub(super) async fn request(
    state: &State,
    sid: &str,
    packet: PacketId,
    payload: Vec<u8>,
) -> Option<(proto::PacketHeader, Vec<u8>)> {
    let (mut stream, mut client) = tokio::io::duplex(65536);
    let mut seq = 0;
    dispatch(
        &mut Ctx {
            stream: &mut stream,
            seq: &mut seq,
            state,
        },
        sid,
        packet,
        &payload,
        "127.0.0.1:1".parse().unwrap(),
    )
    .await
    .unwrap();
    drop(stream);
    crate::net::io::read_packet(&mut client).await.ok()
}
fn create(id: &str, guild: Option<String>) -> Vec<u8> {
    to_payload(&proto::ChannelCreate {
        channel_id: id.into(),
        channel_name: "New channel".into(),
        kind: "text".into(),
        guild_id: guild,
        ..Default::default()
    })
}
fn deny(response: Option<(proto::PacketHeader, Vec<u8>)>) {
    let (header, payload) = response.expect("permission error response");
    assert_eq!(header.packet_id, PacketId::Error as u16);
    assert_eq!(
        proto::ErrorPayload::decode(payload.as_slice())
            .unwrap()
            .code,
        proto::ErrorCode::PermissionDenied as u32
    );
}

#[tokio::test]
async fn listed_account_and_second_device_can_manage_global_channels_but_same_key_other_account_cannot()
 {
    let (state, admin, second, other, dir) = fixture().await;
    let mut events = state.broadcast.subscribe();
    deny(
        request(
            &state,
            &other,
            PacketId::ChannelCreate,
            create("blocked", None),
        )
        .await,
    );
    assert!(
        channels::get_channel(&state.channels, "blocked")
            .await
            .is_none()
    );
    let created = request(
        &state,
        &admin,
        PacketId::ChannelCreate,
        create("global", None),
    )
    .await
    .unwrap();
    assert_eq!(created.0.packet_id, PacketId::ChannelState as u16);
    let notification = events.try_recv().unwrap();
    assert_eq!(notification.channel_id, None);
    assert_eq!(notification.target_session_id, None);
    assert_eq!(
        notification.exclude_session.as_deref(),
        Some(admin.as_str())
    );
    assert!(
        channels::get_channel(&state.channels, "global")
            .await
            .is_some()
    );
    deny(
        request(
            &state,
            &other,
            PacketId::ChannelEdit,
            to_payload(&proto::ChannelEdit {
                channel_id: "global".into(),
                channel_name: "Stolen".into(),
                ..Default::default()
            }),
        )
        .await,
    );
    request(
        &state,
        &second,
        PacketId::ChannelEdit,
        to_payload(&proto::ChannelEdit {
            channel_id: "global".into(),
            channel_name: "Renamed by same account".into(),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(
        channels::get_channel(&state.channels, "global")
            .await
            .unwrap()
            .name,
        "Renamed by same account"
    );
    deny(
        request(
            &state,
            &other,
            PacketId::ChannelDelete,
            to_payload(&proto::ChannelDelete {
                channel_id: "global".into(),
            }),
        )
        .await,
    );
    request(
        &state,
        &second,
        PacketId::ChannelDelete,
        to_payload(&proto::ChannelDelete {
            channel_id: "global".into(),
        }),
    )
    .await;
    assert!(
        channels::get_channel(&state.channels, "global")
            .await
            .is_none()
    );
    for id in ["general", "voice"] {
        deny(
            request(
                &state,
                &admin,
                PacketId::ChannelDelete,
                to_payload(&proto::ChannelDelete {
                    channel_id: id.into(),
                }),
            )
            .await,
        );
        assert!(channels::get_channel(&state.channels, id).await.is_some());
    }
    drop(state);
    std::fs::remove_dir_all(dir).unwrap();
}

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
    super::join(
        &mut stream,
        &mut 0,
        &other,
        "persistent-global",
        &state,
        "127.0.0.1:1".parse().unwrap(),
    )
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
        super::handle_channel_create(
            &mut socket,
            &mut 0,
            &actor,
            &create("ordered-global", None),
            &shared,
        )
        .await
    });
    let created = tokio::time::timeout(std::time::Duration::from_secs(1), events.recv())
        .await
        .unwrap()
        .unwrap();
    let header = proto::PacketHeader::from_bytes(created.data[..12].try_into().unwrap());
    assert_eq!(header.packet_id, PacketId::ChannelCreate as u16);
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
    let header = proto::PacketHeader::from_bytes(deleted.data[..12].try_into().unwrap());
    assert_eq!(header.packet_id, PacketId::ChannelDelete as u16);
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
