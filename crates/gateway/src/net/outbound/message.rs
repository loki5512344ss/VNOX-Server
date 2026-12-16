//! All current outbound control packets, with their generated protobuf bodies.
use crate::proto::{self, PacketId, v5};
use prost::Message;

macro_rules! messages {
    ($($variant:ident($body:ident) => $id:ident),* $(,)?) => {
        #[derive(Clone, Debug)]
        pub enum ServerMessage {
            $($variant(proto::$body),)*
            /// Box the large nested topic/post event to keep queued messages small.
            ForumChanged(Box<proto::ForumChanged>),
            /// Historical acknowledgement is literally `{}` on the wire.
            DmReadAck,
            /// Top-level v5 error body.
            ErrorV5(v5::Error),
            RegisterDeviceResult(v5::RegisterDeviceResult),
            ListDevicesResult(v5::ListDevicesResult),
            PublishPrekeysResult(v5::PublishPrekeysResult),
            ClaimPrekeyResult(v5::ClaimPrekeyResult),
            CountPrekeysResult(v5::CountPrekeysResult),
            SendToDeviceResult(v5::SendToDeviceResult),
            PullToDeviceResult(v5::PullToDeviceResult),
            AckToDeviceResult(v5::AckToDeviceResult),
            PutBlobResult(v5::PutBlobResult),
            GetBlobResult(v5::GetBlobResult),
            DeleteBlobResult(v5::DeleteBlobResult),
            BindInviteResult(v5::BindInviteResult),
            MediaSession(v5::MediaSession),
            JoinChannelResult(v5::JoinChannelResult),
            LeaveChannelResult(v5::LeaveChannelResult),
            CreateChannelResult(v5::CreateChannelResult),
            DeleteChannelResult(v5::DeleteChannelResult),
            EditChannelResult(v5::EditChannelResult),
            ListChannelsResult(v5::ListChannelsResult),
            SendChatMessageResult(v5::SendChatMessageResult),
            AddReactionResult(v5::AddReactionResult),
            RemoveReactionResult(v5::RemoveReactionResult),
            EditMessageResult(v5::EditMessageResult),
            DeleteMessageResult(v5::DeleteMessageResult),
            StartTypingResult(v5::StartTypingResult),
            UpdateReadReceiptResult(v5::UpdateReadReceiptResult),
            ChatMessageEvent(v5::ChatMessageEvent),
            ChatHistoryEvent(v5::ChatHistoryEvent),
            UserJoinEvent(v5::UserJoinEvent),
            UserLeaveEvent(v5::UserLeaveEvent),
            ChannelCreatedEvent(v5::ChannelCreatedEvent),
            ChannelEditedEvent(v5::ChannelEditedEvent),
            ChannelDeletedEvent(v5::ChannelDeletedEvent),
            VoiceStateEvent(v5::VoiceStateEvent),
            ReactionAddedEvent(v5::ReactionAddedEvent),
            ReactionRemovedEvent(v5::ReactionRemovedEvent),
            MessageEditedEvent(v5::MessageEditedEvent),
            MessageDeletedEvent(v5::MessageDeletedEvent),
            TypingEvent(v5::TypingEvent),
            ReadReceiptEvent(v5::ReadReceiptEvent),
        }
        impl ServerMessage {
            fn legacy_payload(&self) -> Option<(PacketId, Vec<u8>)> {
                match self {
                    $(
                        Self::$variant(body) => Some((PacketId::$id, body.encode_to_vec())),
                    )*
                    Self::ForumChanged(body) => {
                        Some((PacketId::ForumChanged, body.encode_to_vec()))
                    }
                    Self::DmReadAck => Some((PacketId::DmReadAck, b"{}".to_vec())),
                    _ => None,
                }
            }

            /// Convert a typed message into its v5 envelope. Errors and Pong use
            /// their v5 bodies; migrated device/voice results use their own bodies;
            /// all not yet migrated messages travel in the temporary LegacyPacket.
            pub(crate) fn server_frame(&self, request_id: u64) -> v5::ServerFrame {
                use v5::server_frame::Body as Out;
                match self {
                    Self::Pong(pong) => v5::ServerFrame {
                        request_id,
                        body: Some(Out::Pong(v5::Pong {
                            timestamp: pong.timestamp,
                        })),
                    },
                    Self::Error(error) => {
                        let code = proto::ErrorCode::from_u32(error.code)
                            .map(v5::codes::from_v4)
                            .unwrap_or(v5::ErrorCode::Internal);
                        v5::ServerFrame {
                            request_id,
                            body: Some(Out::Error(v5::Error {
                                code: code as i32,
                                message: error.message.chars().take(256).collect(),
                                retry_after_ms: 0,
                                protocol_min: 0,
                                protocol_max: 0,
                            })),
                        }
                    }
                    Self::ErrorV5(error) => v5::ServerFrame {
                        request_id,
                        body: Some(Out::Error(error.clone())),
                    },
                    Self::RegisterDeviceResult(r) => result_frame(request_id, Out::RegisterDeviceResult(r.clone())),
                    Self::ListDevicesResult(r) => result_frame(request_id, Out::ListDevicesResult(r.clone())),
                    Self::PublishPrekeysResult(r) => result_frame(request_id, Out::PublishPrekeysResult(r.clone())),
                    Self::ClaimPrekeyResult(r) => result_frame(request_id, Out::ClaimPrekeyResult(r.clone())),
                    Self::CountPrekeysResult(r) => result_frame(request_id, Out::CountPrekeysResult(r.clone())),
                    Self::SendToDeviceResult(r) => result_frame(request_id, Out::SendToDeviceResult(r.clone())),
                    Self::PullToDeviceResult(r) => result_frame(request_id, Out::PullToDeviceResult(r.clone())),
                    Self::AckToDeviceResult(r) => result_frame(request_id, Out::AckToDeviceResult(r.clone())),
                    Self::PutBlobResult(r) => result_frame(request_id, Out::PutBlobResult(r.clone())),
                    Self::GetBlobResult(r) => result_frame(request_id, Out::GetBlobResult(r.clone())),
                    Self::DeleteBlobResult(r) => result_frame(request_id, Out::DeleteBlobResult(r.clone())),
                    Self::BindInviteResult(r) => result_frame(request_id, Out::BindInviteResult(r.clone())),
                    Self::MediaSession(r) => result_frame(request_id, Out::MediaSession(r.clone())),
                    Self::JoinChannelResult(r) => result_frame(request_id, Out::JoinChannelResult(r.clone())),
                    Self::LeaveChannelResult(r) => result_frame(request_id, Out::LeaveChannelResult(r.clone())),
                    Self::CreateChannelResult(r) => result_frame(request_id, Out::CreateChannelResult(r.clone())),
                    Self::DeleteChannelResult(r) => result_frame(request_id, Out::DeleteChannelResult(r.clone())),
                    Self::EditChannelResult(r) => result_frame(request_id, Out::EditChannelResult(r.clone())),
                    Self::ListChannelsResult(r) => result_frame(request_id, Out::ListChannelsResult(r.clone())),
                    Self::SendChatMessageResult(r) => result_frame(request_id, Out::SendChatMessageResult(r.clone())),
                    Self::AddReactionResult(r) => result_frame(request_id, Out::AddReactionResult(r.clone())),
                    Self::RemoveReactionResult(r) => result_frame(request_id, Out::RemoveReactionResult(r.clone())),
                    Self::EditMessageResult(r) => result_frame(request_id, Out::EditMessageResult(r.clone())),
                    Self::DeleteMessageResult(r) => result_frame(request_id, Out::DeleteMessageResult(r.clone())),
                    Self::StartTypingResult(r) => result_frame(request_id, Out::StartTypingResult(r.clone())),
                    Self::UpdateReadReceiptResult(r) => result_frame(request_id, Out::UpdateReadReceiptResult(r.clone())),
                    Self::ChatMessageEvent(r) => result_frame(request_id, Out::ChatMessageEvent(r.clone())),
                    Self::ChatHistoryEvent(r) => result_frame(request_id, Out::ChatHistoryEvent(r.clone())),
                    Self::UserJoinEvent(r) => result_frame(request_id, Out::UserJoinEvent(r.clone())),
                    Self::UserLeaveEvent(r) => result_frame(request_id, Out::UserLeaveEvent(r.clone())),
                    Self::ChannelCreatedEvent(r) => result_frame(request_id, Out::ChannelCreatedEvent(r.clone())),
                    Self::ChannelEditedEvent(r) => result_frame(request_id, Out::ChannelEditedEvent(r.clone())),
                    Self::ChannelDeletedEvent(r) => result_frame(request_id, Out::ChannelDeletedEvent(r.clone())),
                    Self::VoiceStateEvent(r) => result_frame(request_id, Out::VoiceStateEvent(r.clone())),
                    Self::ReactionAddedEvent(r) => result_frame(request_id, Out::ReactionAddedEvent(r.clone())),
                    Self::ReactionRemovedEvent(r) => result_frame(request_id, Out::ReactionRemovedEvent(r.clone())),
                    Self::MessageEditedEvent(r) => result_frame(request_id, Out::MessageEditedEvent(r.clone())),
                    Self::MessageDeletedEvent(r) => result_frame(request_id, Out::MessageDeletedEvent(r.clone())),
                    Self::TypingEvent(r) => result_frame(request_id, Out::TypingEvent(r.clone())),
                    Self::ReadReceiptEvent(r) => result_frame(request_id, Out::ReadReceiptEvent(r.clone())),
                    _ => {
                        if let Some((id, payload)) = self.legacy_payload() {
                            v5::ServerFrame {
                                request_id,
                                body: Some(Out::Legacy(v5::LegacyPacket {
                                    packet_id: id as u32,
                                    payload,
                                })),
                            }
                        } else {
                            v5::ServerFrame {
                                request_id,
                                body: Some(Out::Error(v5::Error {
                                    code: v5::ErrorCode::Internal as i32,
                                    message: "invalid server message".into(),
                                    retry_after_ms: 0,
                                    protocol_min: 0,
                                    protocol_max: 0,
                                })),
                            }
                        }
                    }
                }
            }
        }
    };
}

fn result_frame(request_id: u64, body: v5::server_frame::Body) -> v5::ServerFrame {
    v5::ServerFrame {
        request_id,
        body: Some(body),
    }
}

messages! {
    Hello(Hello) => Hello,
    Session(Session) => Session,
    Error(Error) => Error,
    Pong(Pong) => Pong,
    VoiceSession(VoiceSession) => VoiceSession,
    DmStart(DmStartResponse) => DmStart,
    DmMessage(DmMessage) => DmMessage,
    DmHistory(DmHistory) => DmHistory,
    E2eeDmKeyExchange(E2eeDmKeyExchange) => E2eeDmKeyExchange,
    // The existing server acknowledges with this body under the exchange ID.
    E2eeDmKeyExchangeAccepted(E2eeDmKeyExchangeAck) => E2eeDmKeyExchange,
    E2eeDmKeyExchangeAck(E2eeDmKeyExchangeAck) => E2eeDmKeyExchangeAck,
    E2eeDmMessage(E2eeDmMessage) => E2eeDmMessage,
    E2eeDmHistory(E2eeDmHistory) => E2eeDmHistory,
    GuildCreate(GuildInfo) => GuildCreate,
    GuildDelete(GuildDelete) => GuildDelete,
    GuildList(GuildList) => GuildList,
    GuildMemberJoin(GuildMemberJoin) => GuildMemberJoin,
    GuildMemberLeave(GuildMemberLeave) => GuildMemberLeave,
    GuildMemberKick(GuildMemberKick) => GuildMemberKick,
    UserRoleUpdate(UserRoleUpdate) => UserRoleUpdate,
    RoleCreate(RoleCreate) => RoleCreate,
    RoleDelete(RoleDelete) => RoleDelete,
    InviteCreate(InviteInfo) => InviteCreate,
    InviteAccept(InviteAccept) => InviteAccept,
    InviteDelete(InviteDelete) => InviteDelete,
    GuildAuditLog(GuildAuditLog) => GuildAuditLog,
    GuildMemberList(GuildMemberList) => GuildMemberList,
    GuildRoleAssign(RoleAssign) => GuildRoleAssign,
    GuildRoleUnassign(RoleAssign) => GuildRoleUnassign,
    GuildRoleList(GuildRoleList) => GuildRoleList,
    PresenceSync(PresenceSync) => PresenceSync,
    PresenceEvent(PresenceEvent) => PresenceEvent,
    FriendRequest(FriendRequest) => FriendRequest,
    FriendAccept(FriendAccept) => FriendAccept,
    FriendDecline(SimpleResponse) => FriendDecline,
    FriendRemove(SimpleResponse) => FriendRemove,
    BlockUser(SimpleResponse) => BlockUser,
    UnblockUser(SimpleResponse) => UnblockUser,
    FriendList(FriendList) => FriendList,
    BlockList(BlockList) => BlockList,
    FriendEvent(FriendEvent) => FriendEvent,
    ProfileUpdated(ProfileUpdated) => ProfileUpdated,
    NodeSettingsResult(NodeSettingsResult) => NodeSettingsResult,
    ForumResult(ForumResult) => ForumResult,
    AttachmentResult(AttachmentResult) => AttachmentResult,
    MediaEvent(MediaEvent) => MediaEvent,
    WebhookResult(WebhookResult) => WebhookResult,
    WebhookListResult(WebhookListResult) => WebhookListResult,
    WebhookErrorResult(WebhookErrorResult) => WebhookErrorResult,
}
