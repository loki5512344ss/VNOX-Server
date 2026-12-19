//! Typed outbound control messages; every message travels directly in a v5 frame.
use crate::proto::v5;

macro_rules! messages {
    (
        responses: $($rvar:ident($rbody:ident) => $rout:ident),* $(,)? ;
        pushes: $($pvar:ident($pbody:ident) => $pout:ident),* $(,)?
    ) => {
        #[allow(
            clippy::large_enum_variant,
            reason = "outbound control events include nested forum schemas"
        )]
        #[derive(Clone, Debug)]
        pub enum ServerMessage {
            Pong(v5::Pong),
            /// Top-level v5 error body.
            ErrorV5(v5::Error),
            $($rvar(v5::$rbody),)*
            $($pvar(v5::$pbody),)*
        }
        impl ServerMessage {
            /// Convert a typed message into its v5 envelope. Responses echo the request
            /// id; pushed events always carry `request_id = 0`.
            pub(crate) fn server_frame(&self, request_id: u64) -> v5::ServerFrame {
                use v5::server_frame::Body as Out;
                match self {
                    Self::Pong(pong) => result_frame(request_id, Out::Pong(pong.clone())),
                    Self::ErrorV5(error) => v5::ServerFrame {
                        request_id,
                        body: Some(Out::Error(error.clone())),
                    },
                    $(
                        Self::$rvar(result) => result_frame(request_id, Out::$rout(result.clone())),
                    )*
                    $(
                        Self::$pvar(event) => result_frame(0, Out::$pout(event.clone())),
                    )*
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
    responses:
    RegisterDeviceResult(RegisterDeviceResult) => RegisterDeviceResult,
    ListDevicesResult(ListDevicesResult) => ListDevicesResult,
    PublishPrekeysResult(PublishPrekeysResult) => PublishPrekeysResult,
    ClaimPrekeyResult(ClaimPrekeyResult) => ClaimPrekeyResult,
    CountPrekeysResult(CountPrekeysResult) => CountPrekeysResult,
    SendToDeviceResult(SendToDeviceResult) => SendToDeviceResult,
    PullToDeviceResult(PullToDeviceResult) => PullToDeviceResult,
    AckToDeviceResult(AckToDeviceResult) => AckToDeviceResult,
    PutBlobResult(PutBlobResult) => PutBlobResult,
    GetBlobResult(GetBlobResult) => GetBlobResult,
    DeleteBlobResult(DeleteBlobResult) => DeleteBlobResult,
    BindInviteResult(BindInviteResult) => BindInviteResult,
    MediaSession(MediaSession) => MediaSession,
    JoinChannelResult(JoinChannelResult) => JoinChannelResult,
    LeaveChannelResult(LeaveChannelResult) => LeaveChannelResult,
    CreateChannelResult(CreateChannelResult) => CreateChannelResult,
    DeleteChannelResult(DeleteChannelResult) => DeleteChannelResult,
    EditChannelResult(EditChannelResult) => EditChannelResult,
    ListChannelsResult(ListChannelsResult) => ListChannelsResult,
    SendChatMessageResult(SendChatMessageResult) => SendChatMessageResult,
    AddReactionResult(AddReactionResult) => AddReactionResult,
    RemoveReactionResult(RemoveReactionResult) => RemoveReactionResult,
    EditMessageResult(EditMessageResult) => EditMessageResult,
    DeleteMessageResult(DeleteMessageResult) => DeleteMessageResult,
    StartTypingResult(StartTypingResult) => StartTypingResult,
    UpdateReadReceiptResult(UpdateReadReceiptResult) => UpdateReadReceiptResult,
    StartDmResult(StartDmResult) => StartDmResult,
    SendDmResult(SendDmResult) => SendDmResult,
    GetDmHistoryResult(GetDmHistoryResult) => GetDmHistoryResult,
    AckDmReadResult(AckDmReadResult) => AckDmReadResult,
    ExchangeE2eeDmKeyResult(ExchangeE2eeDmKeyResult) => ExchangeE2eeDmKeyResult,
    AckE2eeDmKeyExchangeResult(AckE2eeDmKeyExchangeResult) => AckE2eeDmKeyExchangeResult,
    SendE2eeDmResult(SendE2eeDmResult) => SendE2eeDmResult,
    GetE2eeDmHistoryResult(GetE2eeDmHistoryResult) => GetE2eeDmHistoryResult,
    RequestFriendResult(RequestFriendResult) => RequestFriendResult,
    AcceptFriendResult(AcceptFriendResult) => AcceptFriendResult,
    DeclineFriendResult(DeclineFriendResult) => DeclineFriendResult,
    RemoveFriendResult(RemoveFriendResult) => RemoveFriendResult,
    ListFriendsResult(ListFriendsResult) => ListFriendsResult,
    BlockUserResult(BlockUserResult) => BlockUserResult,
    UnblockUserResult(UnblockUserResult) => UnblockUserResult,
    ListBlocksResult(ListBlocksResult) => ListBlocksResult,
    UpdatePresenceResult(UpdatePresenceResult) => UpdatePresenceResult,
    SyncPresenceResult(SyncPresenceResult) => SyncPresenceResult,
    CreateGuildResult(CreateGuildResult) => CreateGuildResult,
    DeleteGuildResult(DeleteGuildResult) => DeleteGuildResult,
    ListGuildsResult(ListGuildsResult) => ListGuildsResult,
    JoinGuildResult(JoinGuildResult) => JoinGuildResult,
    LeaveGuildResult(LeaveGuildResult) => LeaveGuildResult,
    KickGuildMemberResult(KickGuildMemberResult) => KickGuildMemberResult,
    CreateRoleResult(CreateRoleResult) => CreateRoleResult,
    DeleteRoleResult(DeleteRoleResult) => DeleteRoleResult,
    AssignRoleResult(AssignRoleResult) => AssignRoleResult,
    UnassignRoleResult(UnassignRoleResult) => UnassignRoleResult,
    ListGuildRolesResult(ListGuildRolesResult) => ListGuildRolesResult,
    CreateInviteResult(CreateInviteResult) => CreateInviteResult,
    AcceptInviteResult(AcceptInviteResult) => AcceptInviteResult,
    DeleteInviteResult(DeleteInviteResult) => DeleteInviteResult,
    GetGuildAuditLogResult(GetGuildAuditLogResult) => GetGuildAuditLogResult,
    ListGuildMembersResult(ListGuildMembersResult) => ListGuildMembersResult,
    CreateWebhookResult(CreateWebhookResult) => CreateWebhookResult,
    ListWebhooksResult(ListWebhooksResult) => ListWebhooksResult,
    RotateWebhookResult(RotateWebhookResult) => RotateWebhookResult,
    RevokeWebhookResult(RevokeWebhookResult) => RevokeWebhookResult,
    ControlMediaResult(ControlMediaResult) => ControlMediaResult,
    UpdateProfileResult(UpdateProfileResult) => UpdateProfileResult,
    UpdateNodeSettingsResult(UpdateNodeSettingsResult) => UpdateNodeSettingsResult,
    ManageForumResult(ManageForumResult) => ManageForumResult,
    UploadAttachmentResult(UploadAttachmentResult) => UploadAttachmentResult,
    FetchAttachmentResult(FetchAttachmentResult) => FetchAttachmentResult;
    pushes:
    ChatMessageEvent(ChatMessageEvent) => ChatMessageEvent,
    ChatHistoryEvent(ChatHistoryEvent) => ChatHistoryEvent,
    UserJoinEvent(UserJoinEvent) => UserJoinEvent,
    UserLeaveEvent(UserLeaveEvent) => UserLeaveEvent,
    ChannelCreatedEvent(ChannelCreatedEvent) => ChannelCreatedEvent,
    ChannelEditedEvent(ChannelEditedEvent) => ChannelEditedEvent,
    ChannelDeletedEvent(ChannelDeletedEvent) => ChannelDeletedEvent,
    VoiceStateEvent(VoiceStateEvent) => VoiceStateEvent,
    ReactionAddedEvent(ReactionAddedEvent) => ReactionAddedEvent,
    ReactionRemovedEvent(ReactionRemovedEvent) => ReactionRemovedEvent,
    MessageEditedEvent(MessageEditedEvent) => MessageEditedEvent,
    MessageDeletedEvent(MessageDeletedEvent) => MessageDeletedEvent,
    TypingEvent(TypingEvent) => TypingEvent,
    ReadReceiptEvent(ReadReceiptEvent) => ReadReceiptEvent,
    DmMessageEvent(DmMessageEvent) => DmMessageEvent,
    E2eeDmKeyExchangeEvent(E2eeDmKeyExchangeEvent) => E2eeDmKeyExchangeEvent,
    E2eeDmKeyExchangeAckEvent(E2eeDmKeyExchangeAckEvent) => E2eeDmKeyExchangeAckEvent,
    E2eeDmMessageEvent(E2eeDmMessageEvent) => E2eeDmMessageEvent,
    FriendEvent(FriendEvent) => FriendEvent,
    PresenceEvent(PresenceEvent) => PresenceEvent,
    UserRoleUpdatedEvent(UserRoleUpdatedEvent) => UserRoleUpdatedEvent,
    VoiceSessionEvent(VoiceSessionEvent) => VoiceSessionEvent,
    MediaEvent(MediaEvent) => MediaEvent,
    ProfileUpdatedEvent(ProfileUpdatedEvent) => ProfileUpdatedEvent,
    NodeSettingsUpdatedEvent(NodeSettingsUpdatedEvent) => NodeSettingsUpdatedEvent,
    ForumChangedEvent(ForumChangedEvent) => ForumChangedEvent,
    Disconnect(Disconnect) => Disconnect
}
