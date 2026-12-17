use crate::support::{fixture, make_guild, ping, read, send, stop, user_id};
use vnox_gateway::proto::v5::{self, client_frame::Body, server_frame::Body as Out};

#[tokio::test]
async fn create_guild_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        301,
        Body::CreateGuild(v5::CreateGuild {
            name: "Guild Alpha".into(),
        }),
    )
    .await;
    let Some(Out::CreateGuildResult(result)) = frame.body else {
        panic!("expected CreateGuildResult");
    };
    let guild = result.guild.unwrap();
    assert_eq!(guild.name, "Guild Alpha");
    assert_eq!(guild.owner_id, user_id());
    assert_eq!(guild.member_count, 1);
    ping(&mut peer, 302).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn delete_guild_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Delete Me").await;
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        303,
        Body::DeleteGuild(v5::DeleteGuild {
            guild_id: guild.clone(),
        }),
    )
    .await;
    let Some(Out::DeleteGuildResult(result)) = frame.body else {
        panic!("expected DeleteGuildResult");
    };
    assert_eq!(result.guild_id, guild);
    assert!(f.state.storage.get_guild(&guild).await.unwrap().is_none());
    ping(&mut peer, 304).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn list_guilds_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let (task, mut peer) = f.connect();
    let frame = send(&mut peer, 305, Body::ListGuilds(v5::ListGuilds {})).await;
    let Some(Out::ListGuildsResult(result)) = frame.body else {
        panic!("expected ListGuildsResult");
    };
    assert!(result.guilds.is_empty());
    ping(&mut peer, 306).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn join_guild_pair_and_role_push_use_expected_request_ids() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, "other", "Joined").await;
    f.state
        .storage
        .add_guild_member(&guild, &user_id())
        .await
        .unwrap();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        307,
        Body::JoinGuild(v5::JoinGuild {
            guild_id: guild.clone(),
        }),
    )
    .await;
    let Some(Out::JoinGuildResult(result)) = frame.body else {
        panic!("expected JoinGuildResult");
    };
    assert_eq!(result.guild_id, guild);
    let push = read(&mut peer).await;
    assert_eq!(push.request_id, 0);
    let Some(Out::UserRoleUpdatedEvent(event)) = push.body else {
        panic!("expected UserRoleUpdatedEvent push");
    };
    assert_eq!(event.user_id, user_id());
    assert_eq!(event.guild_id, guild);
    ping(&mut peer, 308).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn leave_guild_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, "other", "Leave").await;
    f.state
        .storage
        .add_guild_member(&guild, &user_id())
        .await
        .unwrap();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        309,
        Body::LeaveGuild(v5::LeaveGuild {
            guild_id: guild.clone(),
            user_id: String::new(),
        }),
    )
    .await;
    let Some(Out::LeaveGuildResult(result)) = frame.body else {
        panic!("expected LeaveGuildResult");
    };
    assert_eq!(result.guild_id, guild);
    assert_eq!(result.user_id, user_id());
    assert!(
        f.state
            .storage
            .list_user_guilds(&user_id())
            .await
            .unwrap()
            .is_empty()
    );
    ping(&mut peer, 310).await;
    stop(task, peer).await;
    f.cleanup().await;
}

#[tokio::test]
async fn kick_guild_member_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    let guild = make_guild(&f, &user_id(), "Kick").await;
    f.state
        .storage
        .add_guild_member(&guild, "member")
        .await
        .unwrap();
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        311,
        Body::KickGuildMember(v5::KickGuildMember {
            guild_id: guild.clone(),
            user_id: "member".into(),
        }),
    )
    .await;
    let Some(Out::KickGuildMemberResult(result)) = frame.body else {
        panic!("expected KickGuildMemberResult");
    };
    assert_eq!(result.guild_id, guild);
    assert_eq!(result.user_id, "member");
    assert!(
        f.state
            .storage
            .list_user_guilds("member")
            .await
            .unwrap()
            .is_empty()
    );
    ping(&mut peer, 312).await;
    stop(task, peer).await;
    f.cleanup().await;
}
