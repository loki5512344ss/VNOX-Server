#[tokio::test]
async fn account_devices_share_only_metadata_and_older_other_device_proof_does_not_revert_it() {
    let (state, a, _b, _hidden, _voice) = fixture().await;
    let second = session::create(&state.sessions, hex::encode([10; 32]), "Old Name".into()).await;
    let account_id = state.sessions.read().await[&a].account_id.clone();
    state
        .sessions
        .write()
        .await
        .get_mut(&second.session_id)
        .unwrap()
        .account_id = account_id;
    let guild = state
        .storage
        .create_guild(&second.user_id, "Device-owned guild")
        .await
        .unwrap();
    apply(
        &state,
        &a,
        &proof(&[9; 32], now() - 1, "New Name", "/v1/avatars/new"),
    )
    .await
    .unwrap();
    apply(
        &state,
        &second.session_id,
        &proof(&[10; 32], now() - 10, "Old Name", "/v1/avatars/old"),
    )
    .await
    .unwrap();
    let second = state.sessions.read().await[&second.session_id].clone();
    assert_eq!(second.nickname, "New Name");
    assert_eq!(second.avatar_url, "/v1/avatars/new");
    assert_eq!(second.user_id, hex::encode([10; 32]));
    assert_eq!(
        state
            .storage
            .get_guild(&guild)
            .await
            .unwrap()
            .unwrap()
            .owner_id,
        hex::encode([10; 32])
    );
}
use super::{
    BroadcastMsg, ProfileUpdate, ProfileUpdated, State, account, apply, may_deliver,
    proto, session,
};
use crate::{net::io, proto::{PacketId, to_payload}};
