use super::*;

#[test]
fn all_server_result_and_event_bodies_round_trip() {
    let message = sample_chat_message();
    let state = sample_channel_state();
    let bodies = [
        (
            6,
            server_frame::Body::ChatMessageEvent(v5::ChatMessageEvent {
                message: Some(message.clone()),
            }),
        ),
        (
            7,
            server_frame::Body::SendChatMessageResult(v5::SendChatMessageResult {
                message: Some(message.clone()),
            }),
        ),
        (
            8,
            server_frame::Body::ChatHistoryEvent(v5::ChatHistoryEvent {
                channel_id: "general".into(),
                messages: vec![message.clone()],
            }),
        ),
        (
            9,
            server_frame::Body::JoinChannelResult(v5::JoinChannelResult {
                channel: Some(state.clone()),
            }),
        ),
        (
            10,
            server_frame::Body::UserJoinEvent(v5::UserJoinEvent {
                channel_id: "general".into(),
                user_id: "u1".into(),
                nickname: "User".into(),
                account_id: "a1".into(),
                avatar_url: "/v1/avatars/a1".into(),
            }),
        ),
        (
            11,
            server_frame::Body::UserLeaveEvent(v5::UserLeaveEvent {
                channel_id: "general".into(),
                user_id: "u1".into(),
            }),
        ),
        (
            12,
            server_frame::Body::TypingEvent(v5::TypingEvent {
                user_id: "u1".into(),
                nickname: "User".into(),
                channel_id: "general".into(),
            }),
        ),
        (
            13,
            server_frame::Body::ReadReceiptEvent(v5::ReadReceiptEvent {
                channel_id: "general".into(),
                user_id: "u1".into(),
                last_read_message_id: "m1".into(),
            }),
        ),
        (
            14,
            server_frame::Body::StartTypingResult(v5::StartTypingResult {}),
        ),
        (
            29,
            server_frame::Body::UpdateReadReceiptResult(v5::UpdateReadReceiptResult {}),
        ),
        (
            30,
            server_frame::Body::AddReactionResult(v5::AddReactionResult {}),
        ),
        (
            31,
            server_frame::Body::RemoveReactionResult(v5::RemoveReactionResult {}),
        ),
        (
            32,
            server_frame::Body::ReactionAddedEvent(v5::ReactionAddedEvent {
                message_id: "m1".into(),
                channel_id: "general".into(),
                emoji: "+1".into(),
                user_id: "u1".into(),
            }),
        ),
        (
            33,
            server_frame::Body::ReactionRemovedEvent(v5::ReactionRemovedEvent {
                message_id: "m1".into(),
                channel_id: "general".into(),
                emoji: "+1".into(),
                user_id: "u1".into(),
            }),
        ),
        (
            34,
            server_frame::Body::MessageEditedEvent(v5::MessageEditedEvent {
                message: Some(message),
            }),
        ),
        (
            35,
            server_frame::Body::MessageDeletedEvent(v5::MessageDeletedEvent {
                message_id: "m1".into(),
                channel_id: "general".into(),
            }),
        ),
        (
            36,
            server_frame::Body::EditMessageResult(v5::EditMessageResult {}),
        ),
        (
            37,
            server_frame::Body::DeleteMessageResult(v5::DeleteMessageResult {}),
        ),
        (
            38,
            server_frame::Body::LeaveChannelResult(v5::LeaveChannelResult {}),
        ),
        (
            39,
            server_frame::Body::CreateChannelResult(v5::CreateChannelResult {
                channel: Some(state),
            }),
        ),
        (
            40,
            server_frame::Body::DeleteChannelResult(v5::DeleteChannelResult {}),
        ),
        (
            41,
            server_frame::Body::EditChannelResult(v5::EditChannelResult {}),
        ),
        (
            42,
            server_frame::Body::ListChannelsResult(v5::ListChannelsResult {
                channels: vec![v5::ChannelListItem {
                    channel_id: "general".into(),
                    channel_name: "General".into(),
                    kind: v5::ChannelKind::Text as i32,
                    guild_id: None,
                    parent_id: None,
                    position: 0,
                }],
                guild_id: None,
            }),
        ),
        (
            43,
            server_frame::Body::ChannelCreatedEvent(v5::ChannelCreatedEvent {
                channel_id: "new".into(),
                channel_name: "New".into(),
                kind: v5::ChannelKind::Voice as i32,
                guild_id: None,
                parent_id: None,
                position: 1,
            }),
        ),
        (
            44,
            server_frame::Body::ChannelEditedEvent(v5::ChannelEditedEvent {
                channel_id: "new".into(),
                channel_name: "Renamed".into(),
                parent_id: Some("c1".into()),
                position: Some(2),
            }),
        ),
        (
            45,
            server_frame::Body::ChannelDeletedEvent(v5::ChannelDeletedEvent {
                channel_id: "new".into(),
            }),
        ),
        (
            46,
            server_frame::Body::VoiceStateEvent(v5::VoiceStateEvent {
                user_id: "u1".into(),
                channel_id: "voice".into(),
                state: v5::VoiceConnectionState::Disconnected as i32,
            }),
        ),
    ];
    assert_eq!(bodies.len(), 27);
    for (tag, body) in bodies {
        server_round_trip(tag, body);
    }
}

#[test]
fn channel_kind_and_voice_state_enums_decode_by_number() {
    assert_eq!(v5::ChannelKind::try_from(1).unwrap(), v5::ChannelKind::Text);
    assert_eq!(
        v5::ChannelKind::try_from(4).unwrap(),
        v5::ChannelKind::Forum
    );
    assert!(v5::ChannelKind::try_from(9).is_err());
    assert_eq!(
        v5::VoiceConnectionState::try_from(1).unwrap(),
        v5::VoiceConnectionState::Disconnected
    );
}
