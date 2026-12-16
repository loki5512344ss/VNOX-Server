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
