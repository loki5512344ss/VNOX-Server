#[tokio::test]
async fn queued_targeted_history_is_rechecked_after_leave_or_guild_revoke() {
    use std::time::Duration;
    use tokio::io::AsyncReadExt;
    let (state, sid) = fixture().await;
    let history = |channel: &str| BroadcastMsg {
        channel_id: Some(channel.into()),
        exclude_session: None,
        target_session_id: Some(sid.clone()),
        data: ServerMessage::ChatHistoryEvent(v5::ChatHistoryEvent {
            channel_id: channel.into(),
            messages: vec![],
        }),
    };
    // The same queued target/channel envelope is deliverable while subscribed.
    let (mut stream, mut peer) = tokio::io::duplex(65536);
    let mut seq = 2;
    crate::handler::deliver::deliver_frame(&mut crate::net::outbound::SessionSink::new(
        &mut stream, &mut seq),
        &sid,
        &history("general"),
        &state,
    )
    .await
    .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    assert_eq!(frame.request_id, 0);
    assert!(matches!(
        frame.body,
        Some(v5::server_frame::Body::ChatHistoryEvent(event)) if event.channel_id == "general"
    ));
    assert_eq!(seq, 3);

    super::super::leave(&mut crate::net::outbound::SessionSink::new(&mut stream, &mut seq), &sid, "general", &state)
        .await
        .unwrap();
    let (mut stream, mut peer) = tokio::io::duplex(65536);
    crate::handler::deliver::deliver_frame(&mut crate::net::outbound::SessionSink::new(
        &mut stream, &mut seq),
        &sid,
        &history("general"),
        &state,
    )
    .await
    .unwrap();
    assert_eq!(
        seq, 3,
        "discarded history cannot consume an encryption sequence"
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(15), peer.read_u8())
            .await
            .is_err()
    );

    let guild = state
        .storage
        .create_guild("owner", "Private history")
        .await
        .unwrap();
    state
        .storage
        .add_guild_member(&guild, "visitor")
        .await
        .unwrap();
    channels::create(
        &state.channels,
        "private-history",
        "Private",
        channels::ChannelKind::Text,
        Some(guild.clone()),
    )
    .await;
    attempt_join(&state, &sid, "private-history").await;
    let queued = history("private-history");
    {
        let _access = state.access.write().await;
        state
            .storage
            .remove_guild_member(&guild, "visitor")
            .await
            .unwrap();
        super::super::revoke_guild_access(&state, &guild, Some("visitor")).await;
    }
    let (mut stream, mut peer) = tokio::io::duplex(65536);
    crate::handler::deliver::deliver_frame(&mut crate::net::outbound::SessionSink::new(&mut stream, &mut seq), &sid, &queued, &state)
        .await
        .unwrap();
    assert_eq!(seq, 3);
    assert!(
        tokio::time::timeout(Duration::from_millis(15), peer.read_u8())
            .await
            .is_err(),
        "history queued before a guild kick must not be delivered afterwards"
    );
}

#[tokio::test]
async fn repeated_device_sessions_leave_only_after_last_subscription_in_either_order() {
    for reverse in [false, true] {
        let (state, first) = fixture().await;
        let second = session::create(&state.sessions, "visitor".into(), "Visitor".into()).await;
        channels::join(&state.channels, "general", &second.session_id).await;
        let mut events = state.broadcast.subscribe();
        let order = if reverse {
            [second.session_id, first]
        } else {
            [first, second.session_id]
        };
        channels::leave(&state.channels, "general", &order[0]).await;
        broadcast_leave(&state, "general", &order[0]).await;
        assert!(
            events.try_recv().is_err(),
            "remaining session must retain member"
        );
        assert_eq!(channels::members(&state.channels, "general").await.len(), 1);
        channels::leave(&state.channels, "general", &order[1]).await;
        broadcast_leave(&state, "general", &order[1]).await;
        assert!(events.try_recv().is_ok(), "last session must emit leave");
    }
}

#[tokio::test]
async fn snapshot_has_one_member_per_device_and_carries_central_profile() {
    let (state, first) = fixture().await;
    let account = "c3ebd30f-6bb4-4c31-9016-bec57e986c93";
    {
        let mut sessions = state.sessions.write().await;
        let first = sessions.get_mut(&first).unwrap();
        first.account_id = account.into();
        first.avatar_url = format!("/v1/avatars/default/{account}");
    }
    let second = session::create(&state.sessions, "visitor".into(), "Visitor".into()).await;
    {
        let mut sessions = state.sessions.write().await;
        let member = sessions.get_mut(&second.session_id).unwrap();
        member.account_id = account.into();
        member.avatar_url = format!("/v1/avatars/default/{account}");
    }
    let (mut stream, mut peer) = tokio::io::duplex(65536);
    join(&mut crate::net::outbound::SessionSink::new(&mut stream, &mut 0), &second.session_id, "general", &state, "127.0.0.1:1".parse().unwrap())
    .await
    .unwrap();
    let frame = io::read_server_frame(&mut peer).await.unwrap();
    let Some(v5::server_frame::Body::JoinChannelResult(result)) = frame.body else {
        panic!("expected JoinChannelResult");
    };
    let snapshot = result.channel.unwrap();
    assert_eq!(snapshot.members.len(), 1);
    assert_eq!(snapshot.members[0].account_id, account);
    assert_eq!(
        snapshot.members[0].avatar_url,
        format!("/v1/avatars/default/{account}")
    );
    assert_eq!(snapshot.members[0].user_id, "visitor");
}

#[tokio::test]
async fn first_join_snapshot_and_live_join_broadcast_carry_distinct_member_avatars() {
    let (state, owner_sid) = fixture().await;
    {
        let mut sessions = state.sessions.write().await;
        let owner = sessions.get_mut(&owner_sid).unwrap();
        owner.account_id = "owner-account".into();
        owner.avatar_url = "/v1/avatars/owner-hash".into();
        owner.nickname = "Owner Name".into();
    }

    let friend = session::create(
        &state.sessions,
        "friend-device".into(),
        "Friend Name".into(),
    )
    .await;
    {
        let mut sessions = state.sessions.write().await;
        let friend = sessions.get_mut(&friend.session_id).unwrap();
        friend.account_id = "friend-account".into();
        friend.avatar_url = "/v1/avatars/friend-hash".into();
    }

    let mut events = state.broadcast.subscribe();
    let (mut stream, mut peer) = tokio::io::duplex(65536);
    join(&mut crate::net::outbound::SessionSink::new(&mut stream, &mut 0), &friend.session_id, "general", &state, "127.0.0.1:1".parse().unwrap())
    .await
    .unwrap();

    let frame = io::read_server_frame(&mut peer).await.unwrap();
    let Some(v5::server_frame::Body::JoinChannelResult(result)) = frame.body else {
        panic!("expected JoinChannelResult");
    };
    let snapshot = result.channel.unwrap();
    let owner = snapshot
        .members
        .iter()
        .find(|member| member.account_id == "owner-account")
        .unwrap();
    assert_eq!(owner.user_id, "visitor");
    assert_eq!(owner.nickname, "Owner Name");
    assert_eq!(owner.avatar_url, "/v1/avatars/owner-hash");

    let event = events.try_recv().unwrap();
    let v5::server_frame::Body::UserJoinEvent(friend_join) = event_body(&event.data) else {
        panic!("expected UserJoinEvent");
    };
    assert_eq!(friend_join.account_id, "friend-account");
    assert_eq!(friend_join.user_id, "friend-device");
    assert_eq!(friend_join.nickname, "Friend Name");
    assert_eq!(friend_join.avatar_url, "/v1/avatars/friend-hash");
}
use super::{BroadcastMsg, State, broadcast_leave, channels, join, session, set_channel};
use crate::{
    net::{io, outbound::ServerMessage},
    proto::{self, to_payload, v5},
};
fn event_body(message: &ServerMessage) -> v5::server_frame::Body {
    let encoded = crate::net::outbound::encode(message, 0);
    let frame =
        <v5::ServerFrame as prost::Message>::decode(&encoded[4..]).unwrap();
    frame.body.expect("event body")
}
