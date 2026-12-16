use super::client_round_trip;
use vnox_proto::v5::{self, PresenceActivityType, PresenceStatus, client_frame};

#[test]
fn all_eighteen_social_request_bodies_round_trip_in_client_frame() {
    let bodies = [
        (
            100,
            client_frame::Body::StartDm(v5::StartDm {
                target_user_id: "bob".into(),
            }),
        ),
        (
            101,
            client_frame::Body::SendDm(v5::SendDm {
                dm_id: "dm-1".into(),
                content: "hi".into(),
            }),
        ),
        (
            102,
            client_frame::Body::GetDmHistory(v5::GetDmHistory {
                dm_id: "dm-1".into(),
                search_query: Some("hi".into()),
                limit: Some(20),
            }),
        ),
        (
            103,
            client_frame::Body::AckDmRead(v5::AckDmRead {
                dm_id: "dm-1".into(),
            }),
        ),
        (
            104,
            client_frame::Body::ExchangeE2eeDmKey(v5::ExchangeE2eeDmKey {
                dm_id: "dm-1".into(),
                e2ee_public_key: vec![4; 32],
            }),
        ),
        (
            105,
            client_frame::Body::AckE2eeDmKeyExchange(v5::AckE2eeDmKeyExchange {
                dm_id: "dm-1".into(),
            }),
        ),
        (
            106,
            client_frame::Body::SendE2eeDm(v5::SendE2eeDm {
                dm_id: "dm-1".into(),
                ciphertext: vec![5; 16],
            }),
        ),
        (
            107,
            client_frame::Body::GetE2eeDmHistory(v5::GetE2eeDmHistory {
                dm_id: "dm-1".into(),
                limit: Some(10),
            }),
        ),
        (
            108,
            client_frame::Body::RequestFriend(v5::RequestFriend {
                to_user_id: "bob".into(),
            }),
        ),
        (
            109,
            client_frame::Body::AcceptFriend(v5::AcceptFriend {
                from_user_id: "bob".into(),
            }),
        ),
        (
            110,
            client_frame::Body::DeclineFriend(v5::DeclineFriend {
                from_user_id: "bob".into(),
            }),
        ),
        (
            111,
            client_frame::Body::RemoveFriend(v5::RemoveFriend {
                user_id: "bob".into(),
            }),
        ),
        (112, client_frame::Body::ListFriends(v5::ListFriends {})),
        (
            113,
            client_frame::Body::BlockUser(v5::BlockUser {
                user_id: "bob".into(),
            }),
        ),
        (
            114,
            client_frame::Body::UnblockUser(v5::UnblockUser {
                user_id: "bob".into(),
            }),
        ),
        (115, client_frame::Body::ListBlocks(v5::ListBlocks {})),
        (
            116,
            client_frame::Body::UpdatePresence(v5::UpdatePresence {
                status: PresenceStatus::Idle as i32,
                activity_type: PresenceActivityType::Playing as i32,
                activity_text: Some("game".into()),
            }),
        ),
        (117, client_frame::Body::SyncPresence(v5::SyncPresence {})),
    ];
    assert_eq!(bodies.len(), 18);
    for (tag, body) in bodies {
        client_round_trip(tag, body);
    }
}
