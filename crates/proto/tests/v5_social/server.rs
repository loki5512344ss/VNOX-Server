use super::server_round_trip;
use vnox_proto::v5::{self, PresenceActivityType, PresenceStatus, server_frame};

fn dm_message() -> v5::DmMessage {
    v5::DmMessage {
        dm_id: "dm-1".into(),
        sender_id: "alice".into(),
        content: "hello".into(),
        timestamp: 17,
    }
}

fn e2ee_message() -> v5::E2eeDmMessage {
    v5::E2eeDmMessage {
        dm_id: "dm-1".into(),
        sender_id: "alice".into(),
        ciphertext: vec![1, 2, 3],
        timestamp: 18,
    }
}

fn presence() -> v5::PresenceInfo {
    v5::PresenceInfo {
        user_id: "alice".into(),
        nickname: "Alice".into(),
        status: PresenceStatus::DoNotDisturb as i32,
        activity_type: PresenceActivityType::Listening as i32,
        activity_text: Some("music".into()),
    }
}

#[test]
fn all_twenty_four_social_server_bodies_round_trip_in_server_frame() {
    let bodies = [
        (
            100,
            server_frame::Body::StartDmResult(v5::StartDmResult {
                dm_id: "dm-1".into(),
                other_user_id: "bob".into(),
                other_nickname: "Bob".into(),
                messages: vec![dm_message()],
                unread_count: 2,
                other_account_id: "acc".into(),
            }),
        ),
        (
            101,
            server_frame::Body::SendDmResult(v5::SendDmResult {
                dm_id: "dm-1".into(),
                sender_id: "alice".into(),
                content: "hi".into(),
                timestamp: 17,
            }),
        ),
        (
            102,
            server_frame::Body::GetDmHistoryResult(v5::GetDmHistoryResult {
                dm_id: "dm-1".into(),
                messages: vec![dm_message()],
            }),
        ),
        (
            103,
            server_frame::Body::AckDmReadResult(v5::AckDmReadResult {}),
        ),
        (
            104,
            server_frame::Body::ExchangeE2eeDmKeyResult(v5::ExchangeE2eeDmKeyResult {
                dm_id: "dm-1".into(),
            }),
        ),
        (
            105,
            server_frame::Body::AckE2eeDmKeyExchangeResult(v5::AckE2eeDmKeyExchangeResult {}),
        ),
        (
            106,
            server_frame::Body::SendE2eeDmResult(v5::SendE2eeDmResult {
                dm_id: "dm-1".into(),
                sender_id: "alice".into(),
                ciphertext: vec![6; 8],
                timestamp: 18,
            }),
        ),
        (
            107,
            server_frame::Body::GetE2eeDmHistoryResult(v5::GetE2eeDmHistoryResult {
                dm_id: "dm-1".into(),
                messages: vec![e2ee_message()],
            }),
        ),
        (
            108,
            server_frame::Body::RequestFriendResult(v5::RequestFriendResult {
                to_user_id: "bob".into(),
            }),
        ),
        (
            109,
            server_frame::Body::AcceptFriendResult(v5::AcceptFriendResult {
                from_user_id: "bob".into(),
            }),
        ),
        (
            110,
            server_frame::Body::DeclineFriendResult(v5::DeclineFriendResult {}),
        ),
        (
            111,
            server_frame::Body::RemoveFriendResult(v5::RemoveFriendResult {}),
        ),
        (
            112,
            server_frame::Body::ListFriendsResult(v5::ListFriendsResult {
                friends: vec![v5::FriendInfo {
                    user_id: "bob".into(),
                    nickname: "Bob".into(),
                    status: PresenceStatus::Online as i32,
                    since: 3,
                }],
            }),
        ),
        (
            113,
            server_frame::Body::BlockUserResult(v5::BlockUserResult {}),
        ),
        (
            114,
            server_frame::Body::UnblockUserResult(v5::UnblockUserResult {}),
        ),
        (
            115,
            server_frame::Body::ListBlocksResult(v5::ListBlocksResult {
                blocked: vec!["bob".into()],
            }),
        ),
        (
            116,
            server_frame::Body::UpdatePresenceResult(v5::UpdatePresenceResult {}),
        ),
        (
            117,
            server_frame::Body::SyncPresenceResult(v5::SyncPresenceResult {
                presences: vec![presence()],
            }),
        ),
        (
            118,
            server_frame::Body::DmMessageEvent(v5::DmMessageEvent {
                dm_id: "dm-1".into(),
                sender_id: "alice".into(),
                content: "hi".into(),
                timestamp: 17,
            }),
        ),
        (
            119,
            server_frame::Body::E2eeDmKeyExchangeEvent(v5::E2eeDmKeyExchangeEvent {
                dm_id: "dm-1".into(),
                e2ee_public_key: vec![7; 32],
            }),
        ),
        (
            120,
            server_frame::Body::E2eeDmKeyExchangeAckEvent(v5::E2eeDmKeyExchangeAckEvent {
                dm_id: "dm-1".into(),
            }),
        ),
        (
            121,
            server_frame::Body::E2eeDmMessageEvent(v5::E2eeDmMessageEvent {
                dm_id: "dm-1".into(),
                sender_id: "alice".into(),
                ciphertext: vec![8; 8],
                timestamp: 18,
            }),
        ),
        (
            122,
            server_frame::Body::FriendEvent(v5::FriendEvent {
                event: v5::FriendEventType::RequestReceived as i32,
                user_id: "alice".into(),
                nickname: Some("Alice".into()),
            }),
        ),
        (
            123,
            server_frame::Body::PresenceEvent(v5::PresenceEvent {
                user_id: "alice".into(),
                nickname: "Alice".into(),
                status: PresenceStatus::Online as i32,
                activity_type: PresenceActivityType::Custom as i32,
                activity_text: Some("busy".into()),
            }),
        ),
    ];
    assert_eq!(bodies.len(), 24);
    for (tag, body) in bodies {
        server_round_trip(tag, body);
    }
}

#[test]
fn typed_values_have_closed_sets() {
    assert_eq!(PresenceStatus::Unspecified as i32, 0);
    assert_eq!(PresenceStatus::Offline as i32, 4);
    assert_eq!(PresenceActivityType::Unspecified as i32, 0);
    assert_eq!(PresenceActivityType::Custom as i32, 5);
    assert_eq!(v5::FriendEventType::Unspecified as i32, 0);
    assert_eq!(v5::FriendEventType::RequestAccepted as i32, 2);
}
