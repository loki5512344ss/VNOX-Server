//! All current outbound control packets, with their generated protobuf bodies.
use crate::proto::{self, PacketId};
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
        }
        impl ServerMessage {
            pub(crate) fn payload(&self) -> (PacketId, Vec<u8>) {
                match self {
                    $(Self::$variant(body) => (PacketId::$id, body.encode_to_vec()),)*
                    Self::ForumChanged(body) => (PacketId::ForumChanged, body.encode_to_vec()),
                    Self::DmReadAck => (PacketId::DmReadAck, b"{}".to_vec()),
                }
            }

            /// Convert a typed message into its v5 envelope. Errors and Pong use their new
            /// v5 bodies; all not yet migrated messages travel in the temporary LegacyPacket.
            pub(crate) fn server_frame(&self, request_id: u64) -> crate::proto::v5::ServerFrame {
                use crate::proto::v5;
                use crate::proto::v5::server_frame::Body;
                match self {
                    Self::Pong(pong) => v5::ServerFrame {
                        request_id,
                        body: Some(Body::Pong(v5::Pong {
                            timestamp: pong.timestamp,
                        })),
                    },
                    Self::Error(error) => {
                        let code = crate::proto::ErrorCode::from_u32(error.code)
                            .map(v5::codes::from_v4)
                            .unwrap_or(v5::ErrorCode::Internal);
                        v5::ServerFrame {
                            request_id,
                            body: Some(Body::Error(v5::Error {
                                code: code as i32,
                                message: error.message.chars().take(256).collect(),
                                retry_after_ms: 0,
                                protocol_min: 0,
                                protocol_max: 0,
                            })),
                        }
                    }
                    _ => {
                        let (id, payload) = self.payload();
                        v5::ServerFrame {
                            request_id,
                            body: Some(Body::Legacy(v5::LegacyPacket {
                                packet_id: id as u32,
                                payload,
                            })),
                        }
                    }
                }
            }
        }
    };
}

messages! {
    Hello(Hello) => Hello,
    Session(Session) => Session,
    Error(Error) => Error,
    Pong(Pong) => Pong,
    VoiceSession(VoiceSession) => VoiceSession,
    VoiceState(VoiceState) => VoiceState,
    ChannelState(ChannelState) => ChannelState,
    ChannelCreate(ChannelCreate) => ChannelCreate,
    ChannelDelete(ChannelDelete) => ChannelDelete,
    ChannelEdit(ChannelEdit) => ChannelEdit,
    ChannelList(ChannelList) => ChannelList,
    UserJoin(UserJoin) => UserJoin,
    UserLeave(UserLeave) => UserLeave,
    ChatMessage(ChatMessage) => ChatMessage,
    ChatHistory(ChatHistory) => ChatHistory,
    MessageEdit(ChatMessage) => MessageEdit,
    MessageDelete(MessageDelete) => MessageDelete,
    MessageReactionAdd(ReactionPayload) => MessageReactionAdd,
    MessageReactionRemove(ReactionPayload) => MessageReactionRemove,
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
    ReadReceiptBroadcast(ReadReceiptBroadcast) => ReadReceiptBroadcast,
    TypingStart(TypingBroadcast) => TypingStart,
    ProfileUpdated(ProfileUpdated) => ProfileUpdated,
    NodeSettingsResult(NodeSettingsResult) => NodeSettingsResult,
    ForumResult(ForumResult) => ForumResult,
    AttachmentResult(AttachmentResult) => AttachmentResult,
    MediaEvent(MediaEvent) => MediaEvent,
    WebhookResult(WebhookResult) => WebhookResult,
    WebhookListResult(WebhookListResult) => WebhookListResult,
    WebhookErrorResult(WebhookErrorResult) => WebhookErrorResult,
    DeviceResult(DeviceResult) => DeviceResult,
    ToDeviceResult(ToDeviceResult) => ToDeviceResult,
    OpaqueBlobResult(OpaqueBlobResult) => OpaqueBlobResult,
    InviteResult(InviteResult) => InviteResult,
    MediaSessionResult(MediaSessionResult) => MediaSessionResult,
}
