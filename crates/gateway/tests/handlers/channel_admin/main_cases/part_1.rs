use crate::{
    domain::{channels, config, session, storage::Storage},
    handler::{Ctx, chat},
    proto::v5::{self, client_frame::Body, server_frame::Body as Out},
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
        toml::from_str(include_str!("../../../../../../dev/config.toml")).unwrap();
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
    body: Body,
) -> Option<v5::ServerFrame> {
    let (mut stream, mut client) = tokio::io::duplex(65536);
    let mut seq = 0;
    {
        let mut sink = crate::net::outbound::SessionSink::new(&mut stream, &mut seq);
        sink.set_request_id(42);
        let mut ctx = Ctx {
            outbound: &mut sink,
            state,
        };
        chat::handle(&mut ctx, sid, body, "127.0.0.1:1".parse().unwrap())
            .await
            .unwrap();
    }
    drop(stream);
    crate::net::io::read_server_frame(&mut client).await.ok()
}
pub(super) fn create_request(id: &str, guild: Option<String>) -> v5::CreateChannel {
    v5::CreateChannel {
        channel_id: id.into(),
        channel_name: "New channel".into(),
        kind: v5::ChannelKind::Text as i32,
        guild_id: guild,
        ..Default::default()
    }
}
fn create(id: &str, guild: Option<String>) -> Body {
    Body::CreateChannel(create_request(id, guild))
}
fn edit(id: &str, name: &str) -> Body {
    Body::EditChannel(v5::EditChannel {
        channel_id: id.into(),
        channel_name: name.into(),
        ..Default::default()
    })
}
fn delete(id: &str) -> Body {
    Body::DeleteChannel(v5::DeleteChannel {
        channel_id: id.into(),
    })
}
fn error_code(response: Option<v5::ServerFrame>) -> v5::ErrorCode {
    let frame = response.expect("permission error response");
    let Some(Out::Error(error)) = frame.body else {
        panic!("expected top-level Error");
    };
    v5::codes::error_code_or_internal(error.code)
}
fn deny(response: Option<v5::ServerFrame>) {
    assert_eq!(error_code(response), v5::ErrorCode::Forbidden);
}
fn ok(response: Option<v5::ServerFrame>) -> Out {
    let frame = response.expect("success response");
    assert_eq!(frame.request_id, 42);
    frame.body.expect("response body")
}

#[tokio::test]
async fn listed_account_and_second_device_can_manage_global_channels_but_same_key_other_account_cannot()
 {
    let (state, admin, second, other, dir) = fixture().await;
    let mut events = state.broadcast.subscribe();
    deny(request(&state, &other, create("blocked", None)).await);
    assert!(
        channels::get_channel(&state.channels, "blocked")
            .await
            .is_none()
    );
    let created = ok(request(&state, &admin, create("global", None)).await);
    assert!(matches!(created, Out::CreateChannelResult(_)));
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
    deny(request(&state, &other, edit("global", "Stolen")).await);
    ok(
        request(
            &state,
            &second,
            edit("global", "Renamed by same account"),
        )
        .await,
    );
    assert_eq!(
        channels::get_channel(&state.channels, "global")
            .await
            .unwrap()
            .name,
        "Renamed by same account"
    );
    deny(request(&state, &other, delete("global")).await);
    ok(request(&state, &second, delete("global")).await);
    assert!(
        channels::get_channel(&state.channels, "global")
            .await
            .is_none()
    );
    for id in ["general", "voice"] {
        deny(request(&state, &admin, delete(id)).await);
        assert!(channels::get_channel(&state.channels, id).await.is_some());
    }
    drop(state);
    std::fs::remove_dir_all(dir).unwrap();
}
