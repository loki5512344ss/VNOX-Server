//! Shared validation and authorization helpers for content group forum operations.
use crate::{
    domain::{
        channels::{Channel, ChannelKind},
        permissions::Permissions,
        session::Session,
    },
    net::state::State,
    proto::v5::{self, Capability, ErrorCode, ForumAuthor},
};
use anyhow::Result;

pub(crate) type Rejection = (ErrorCode, &'static str);
pub(crate) fn invalid(message: &'static str) -> Rejection {
    (ErrorCode::InvalidRequest, message)
}
pub(crate) fn text(value: &str, max: usize, multiline: bool) -> bool {
    value.chars().count() <= max
        && !value.chars().any(|c| {
            (c.is_control() && !(multiline && matches!(c, '\n' | '\t')))
                || matches!(
                    c,
                    '\u{061c}'
                        | '\u{200e}'
                        | '\u{200f}'
                        | '\u{202a}'..='\u{202e}'
                        | '\u{2066}'..='\u{2069}'
                )
        })
}
pub(crate) fn uuid(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|id| !id.is_nil() && id.to_string() == value)
}
pub(crate) fn author(session: &Session) -> ForumAuthor {
    ForumAuthor {
        user_id: session.user_id.clone(),
        account_id: session.account_id.clone(),
        nickname: session.nickname.clone(),
        avatar_url: session.avatar_url.clone(),
        in_voice: false,
    }
}

pub(crate) async fn authorize(
    state: &State,
    session: &Session,
    channel: &Channel,
    posting: bool,
) -> Result<std::result::Result<(), Rejection>> {
    if !session.capabilities.contains(&Capability::Forums) {
        return Ok(Err((
            ErrorCode::CapabilityRequired,
            "forum support was not negotiated",
        )));
    }
    if channel.kind != ChannelKind::Forum
        || session.channel_id.as_deref() != Some(channel.id.as_str())
        || !channel.members.contains(&session.session_id)
    {
        return Ok(Err((
            ErrorCode::Forbidden,
            "open this forum before reading or posting",
        )));
    }
    if let Some(guild) = &channel.guild_id {
        if !state
            .storage
            .list_user_guilds(&session.user_id)
            .await?
            .iter()
            .any(|membership| membership.id == *guild)
        {
            return Ok(Err((ErrorCode::Forbidden, "guild membership required")));
        }
        if posting {
            let owner = state
                .storage
                .get_guild(guild)
                .await?
                .is_some_and(|guild| guild.owner_id == session.user_id);
            let permissions = state
                .storage
                .get_user_role_perms(guild, &session.user_id)
                .await?;
            if !owner && !Permissions::from_role_perms(&permissions).has(Permissions::MESSAGE_SEND)
            {
                return Ok(Err((
                    ErrorCode::Forbidden,
                    "MESSAGE_SEND permission required",
                )));
            }
        }
    }
    Ok(Ok(()))
}

pub(crate) async fn reject(
    outbound: &mut impl crate::net::outbound::MessageSink,
    code: ErrorCode,
    error: &str,
) -> Result<()> {
    outbound
        .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
            code: code as i32,
            message: error.chars().take(256).collect(),
            retry_after_ms: 0,
            protocol_min: 0,
            protocol_max: 0,
        }))
        .await
}
