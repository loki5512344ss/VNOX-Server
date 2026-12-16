//! LNEx v5 chat and channel bodies round-trip inside frames.
#![allow(
    clippy::unwrap_used,
    reason = "integration tests use explicit assertions"
)]
use prost::Message;
use vnox_proto::v5::{self, ClientFrame, ServerFrame, client_frame, server_frame};

mod server;

fn client_round_trip(tag: u32, body: client_frame::Body) {
    let frame = ClientFrame {
        request_id: u64::from(tag),
        body: Some(body),
    };
    let bytes = frame.encode_to_vec();
    assert_eq!(ClientFrame::decode(bytes.as_slice()).unwrap(), frame);
    assert_eq!(frame.encode_to_vec(), bytes);
}

fn server_round_trip(tag: u32, body: server_frame::Body) {
    let frame = ServerFrame {
        request_id: u64::from(tag),
        body: Some(body),
    };
    let bytes = frame.encode_to_vec();
    assert_eq!(ServerFrame::decode(bytes.as_slice()).unwrap(), frame);
    assert_eq!(frame.encode_to_vec(), bytes);
}

fn sample_channel_state() -> v5::ChannelState {
    v5::ChannelState {
        channel_id: "general".into(),
        channel_name: "General".into(),
        kind: v5::ChannelKind::Text as i32,
        members: vec![v5::MemberInfo {
            user_id: "u1".into(),
            nickname: "User".into(),
            in_voice: true,
            account_id: "a1".into(),
            avatar_url: "/v1/avatars/a1".into(),
        }],
        voice_endpoint: "127.0.0.1:7700".into(),
        guild_id: Some("g1".into()),
        parent_id: Some("c1".into()),
        position: 3,
    }
}

fn sample_chat_message() -> v5::ChatMessage {
    v5::ChatMessage {
        message_id: "m1".into(),
        channel_id: "general".into(),
        sender_id: "u1".into(),
        content: "hello".into(),
        timestamp: 123,
        edited: true,
        reply_to: Some("m0".into()),
    }
}

#[test]
fn all_thirteen_request_bodies_round_trip_in_client_frame() {
    let bodies = [
        (
            4,
            client_frame::Body::SendChatMessage(v5::SendChatMessage {
                message_id: "m1".into(),
                channel_id: "general".into(),
                content: "hello".into(),
                timestamp: 123,
                reply_to: Some("m0".into()),
            }),
        ),
        (
            5,
            client_frame::Body::JoinChannel(v5::JoinChannel {
                channel_id: "general".into(),
            }),
        ),
        (
            6,
            client_frame::Body::LeaveChannel(v5::LeaveChannel {
                channel_id: "general".into(),
            }),
        ),
        (
            7,
            client_frame::Body::CreateChannel(v5::CreateChannel {
                channel_id: "new".into(),
                channel_name: "New".into(),
                kind: v5::ChannelKind::Text as i32,
                guild_id: Some("g1".into()),
                parent_id: Some("c1".into()),
                position: 4,
            }),
        ),
        (
            8,
            client_frame::Body::DeleteChannel(v5::DeleteChannel {
                channel_id: "new".into(),
            }),
        ),
        (
            9,
            client_frame::Body::EditChannel(v5::EditChannel {
                channel_id: "new".into(),
                channel_name: "Renamed".into(),
                parent_id: Some("c1".into()),
                position: Some(5),
            }),
        ),
        (
            10,
            client_frame::Body::ListChannels(v5::ListChannels {
                guild_id: Some("g1".into()),
            }),
        ),
        (
            11,
            client_frame::Body::AddReaction(v5::AddReaction {
                message_id: "m1".into(),
                channel_id: "general".into(),
                emoji: "+1".into(),
            }),
        ),
        (
            12,
            client_frame::Body::RemoveReaction(v5::RemoveReaction {
                message_id: "m1".into(),
                channel_id: "general".into(),
                emoji: "+1".into(),
            }),
        ),
        (
            13,
            client_frame::Body::EditMessage(v5::EditMessage {
                message_id: "m1".into(),
                channel_id: "general".into(),
                content: "edited".into(),
            }),
        ),
        (
            14,
            client_frame::Body::DeleteMessage(v5::DeleteMessage {
                message_id: "m1".into(),
                channel_id: "general".into(),
            }),
        ),
        (
            29,
            client_frame::Body::StartTyping(v5::StartTyping {
                channel_id: "general".into(),
            }),
        ),
        (
            30,
            client_frame::Body::UpdateReadReceipt(v5::UpdateReadReceipt {
                channel_id: "general".into(),
                last_read_message_id: "m1".into(),
            }),
        ),
    ];
    assert_eq!(bodies.len(), 13);
    for (tag, body) in bodies {
        client_round_trip(tag, body);
    }
}
