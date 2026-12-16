//! Thin conversion between LNEx v5 chat/channel bodies and the internal models.
use crate::{
    domain::channels::{Channel, ChannelKind},
    net::outbound::ServerMessage,
    proto::{self, v5},
};

pub(crate) fn error(code: v5::ErrorCode, message: impl Into<String>) -> ServerMessage {
    error_with_retry(code, message, 0)
}

pub(crate) fn error_with_retry(
    code: v5::ErrorCode,
    message: impl Into<String>,
    retry_after_ms: u32,
) -> ServerMessage {
    ServerMessage::ErrorV5(v5::Error {
        code: code as i32,
        message: message.into().chars().take(256).collect(),
        retry_after_ms,
        protocol_min: 0,
        protocol_max: 0,
    })
}

pub(crate) fn channel_kind_from_v5(raw: i32) -> Option<ChannelKind> {
    match v5::ChannelKind::try_from(raw).ok()? {
        v5::ChannelKind::Text => Some(ChannelKind::Text),
        v5::ChannelKind::Voice => Some(ChannelKind::Voice),
        v5::ChannelKind::Category => Some(ChannelKind::Category),
        v5::ChannelKind::Forum => Some(ChannelKind::Forum),
        v5::ChannelKind::Unspecified => None,
    }
}

pub(crate) fn channel_kind_to_v5(kind: &ChannelKind) -> i32 {
    let kind = match kind {
        ChannelKind::Text => v5::ChannelKind::Text,
        ChannelKind::Voice => v5::ChannelKind::Voice,
        ChannelKind::Category => v5::ChannelKind::Category,
        ChannelKind::Forum => v5::ChannelKind::Forum,
    };
    kind as i32
}

pub(crate) fn chat_message_to_v5(message: &proto::ChatMessage) -> v5::ChatMessage {
    v5::ChatMessage {
        message_id: message.message_id.clone(),
        channel_id: message.channel_id.clone(),
        sender_id: message.sender_id.clone(),
        content: message.content.clone(),
        timestamp: message.timestamp,
        edited: message.edited,
        reply_to: message.reply_to.clone(),
    }
}

pub(crate) fn chat_message_from_request(request: v5::SendChatMessage) -> proto::ChatMessage {
    proto::ChatMessage {
        message_id: request.message_id,
        channel_id: request.channel_id,
        sender_id: String::new(),
        content: request.content,
        timestamp: request.timestamp,
        edited: false,
        reply_to: request.reply_to,
    }
}

pub(crate) fn chat_event(message: &proto::ChatMessage) -> ServerMessage {
    ServerMessage::ChatMessageEvent(v5::ChatMessageEvent {
        message: Some(chat_message_to_v5(message)),
    })
}

pub(crate) fn channel_state(
    channel: &Channel,
    members: Vec<v5::MemberInfo>,
    voice_endpoint: String,
) -> v5::ChannelState {
    v5::ChannelState {
        channel_id: channel.id.clone(),
        channel_name: channel.name.clone(),
        kind: channel_kind_to_v5(&channel.kind),
        members,
        voice_endpoint,
        guild_id: channel.guild_id.clone(),
        parent_id: channel.parent_id.clone(),
        position: channel.position,
    }
}

pub(crate) fn voice_state_event(user_id: &str, channel_id: &str) -> v5::VoiceStateEvent {
    v5::VoiceStateEvent {
        user_id: user_id.to_owned(),
        channel_id: channel_id.to_owned(),
        state: v5::VoiceConnectionState::Disconnected as i32,
    }
}
