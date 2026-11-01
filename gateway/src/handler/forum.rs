//! Real topic/reply operations. Forum posts never pass through generic chat mutation APIs.
use crate::{
    domain::{
        channels::{self, Channel, ChannelKind},
        permissions::Permissions,
        session::{self, Session},
    },
    net::{
        io,
        state::{BroadcastMsg, State},
    },
    proto::{
        self, ForumChanged, ForumOperation, ForumRequest, ForumResult, MemberInfo, PacketId,
        encode_packet, to_payload,
    },
};
use anyhow::Result;
use prost::Message;
use tokio::io::{AsyncRead, AsyncWrite};

type Rejection = (proto::ErrorCode, &'static str);
fn invalid(message: &'static str) -> Rejection {
    (proto::ErrorCode::InvalidPacket, message)
}
fn text(value: &str, max: usize, multiline: bool) -> bool {
    value.chars().count()<=max && !value.chars().any(|c|(c.is_control() && !(multiline && matches!(c,'\n'|'\t'))) || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn uuid(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|id| !id.is_nil() && id.to_string() == value)
}
fn author(session: &Session) -> MemberInfo {
    MemberInfo {
        user_id: session.user_id.clone(),
        account_id: session.account_id.clone(),
        nickname: session.nickname.clone(),
        avatar_url: session.avatar_url.clone(),
        in_voice: false,
    }
}

async fn authorize(
    state: &State,
    session: &Session,
    channel: &Channel,
    posting: bool,
) -> Result<std::result::Result<(), Rejection>> {
    if !session.client_features.forums {
        return Ok(Err(invalid("forum support was not negotiated")));
    }
    if channel.kind != ChannelKind::Forum
        || session.channel_id.as_deref() != Some(channel.id.as_str())
        || !channel.members.contains(&session.session_id)
    {
        return Ok(Err((
            proto::ErrorCode::PermissionDenied,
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
            return Ok(Err((
                proto::ErrorCode::PermissionDenied,
                "guild membership required",
            )));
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
                    proto::ErrorCode::PermissionDenied,
                    "MESSAGE_SEND permission required",
                )));
            }
        }
    }
    Ok(Ok(()))
}

pub async fn handle(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    seq: &mut u32,
    sid: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    let request = if payload.len() <= 70 * 1024 {
        ForumRequest::decode(payload).ok()
    } else {
        None
    };
    let Some(request) = request else {
        return send(
            stream,
            seq,
            ForumResult {
                error_code: proto::ErrorCode::InvalidPacket as u32,
                error: "invalid forum request".into(),
                ..Default::default()
            },
        )
        .await;
    };
    let mut result = ForumResult {
        request_id: request.request_id.clone(),
        operation: request.operation,
        channel_id: request.channel_id.clone(),
        topic_id: request.topic_id.clone(),
        ..Default::default()
    };
    let guard = state.access.read().await;
    let operation = ForumOperation::try_from(request.operation).ok();
    let posting = matches!(
        operation,
        Some(ForumOperation::Create | ForumOperation::Reply)
    );
    let session = session::get(&state.sessions, sid).await;
    let channel = channels::get_channel(&state.channels, &request.channel_id).await;
    let rejection = if request.request_id.is_empty()
        || request.request_id.len() > 128
        || request.channel_id.is_empty()
        || request.channel_id.len() > 128
    {
        Some(invalid("request_id and channel_id are required"))
    } else if request.offset > 100_000 {
        Some(invalid("forum offset is too large"))
    } else if operation.is_none() || operation == Some(ForumOperation::Unspecified) {
        Some(invalid("unsupported forum operation"))
    } else if channel.is_none() {
        Some((proto::ErrorCode::ChannelNotFound, "forum not found"))
    } else if session.is_none() {
        Some((proto::ErrorCode::AuthFailed, "session not found"))
    } else {
        authorize(
            state,
            session.as_ref().expect("checked session"),
            channel.as_ref().expect("checked forum"),
            posting,
        )
        .await?
        .err()
    };
    if let Some((code, error)) = rejection {
        result.error_code = code as u32;
        result.error = error.into();
        drop(guard);
        return send(stream, seq, result).await;
    }
    let session = session.expect("checked session");
    if !state.rate_limiter.try_consume(sid) {
        result.error_code = proto::ErrorCode::RateLimited as u32;
        result.error = "forum requests are too frequent".into();
        drop(guard);
        return send(stream, seq, result).await;
    }
    let outcome:Result<std::result::Result<Option<ForumChanged>,Rejection>>=async {
        match operation.expect("checked operation") {
            ForumOperation::List=>{
                let limit=if request.limit==0 {20} else {request.limit.min(50)};
                result.topics=state.storage.forum_list(&request.channel_id,request.offset,limit+1).await?;
                result.has_more=result.topics.len()>limit as usize;result.topics.truncate(limit as usize);Ok(Ok(None))
            }
            ForumOperation::Open=>{
                if !uuid(&request.topic_id) {return Ok(Err(invalid("valid topic_id is required")));}
                let Some(topic)=state.storage.forum_topic(&request.channel_id,&request.topic_id).await? else {return Ok(Err((proto::ErrorCode::ChannelNotFound,"topic not found in this forum")))};
                let limit=if request.limit==0 {50} else {request.limit.min(100)};
                let posts=state.storage.forum_posts(&request.channel_id,&request.topic_id,request.offset,limit+1).await?;
                let mut bytes=0;let mut count=0;
                for post in &posts {if count>=limit as usize || bytes+post.encoded_len()>2*1024*1024 {break;}bytes+=post.encoded_len();count+=1;}
                result.has_more=posts.len()>count;result.posts=posts.into_iter().take(count).collect();result.topics.push(topic);Ok(Ok(None))
            }
            ForumOperation::Create=>{
                let title=request.title.trim();let content=request.content.trim();
                if !uuid(&request.topic_id) || !uuid(&request.message_id) || title.is_empty() || !text(title,160,false) || content.is_empty() || content.len()>64*1024 || !text(content,16000,true) {return Ok(Err(invalid("topic/message UUIDs, title (1–160) and body (1–16000 characters, 64 KiB maximum) are required")));}
                let (topic,post)=state.storage.forum_create(&request.topic_id,&request.message_id,&request.channel_id,title,content,&author(&session)).await?;
                result.topics.push(topic.clone());result.posts.push(post.clone());Ok(Ok(Some(ForumChanged {channel_id:request.channel_id.clone(),topic:Some(topic),post:Some(post)})))
            }
            ForumOperation::Reply=>{
                let content=request.content.trim();
                if !uuid(&request.topic_id) || !uuid(&request.message_id) || content.is_empty() || content.len()>64*1024 || !text(content,16000,true) {return Ok(Err(invalid("topic/message UUIDs and body (1–16000 characters, 64 KiB maximum) are required")));}
                if state.storage.forum_topic(&request.channel_id,&request.topic_id).await?.is_none() {return Ok(Err((proto::ErrorCode::ChannelNotFound,"topic not found in this forum")));}
                let (topic,post)=state.storage.forum_reply(&request.message_id,&request.channel_id,&request.topic_id,content,&author(&session)).await?;
                result.topics.push(topic.clone());result.posts.push(post.clone());Ok(Ok(Some(ForumChanged {channel_id:request.channel_id.clone(),topic:Some(topic),post:Some(post)})))
            }
            ForumOperation::Unspecified=>Ok(Err(invalid("unsupported forum operation"))),
        }
    }.await;
    match outcome {
        Ok(Ok(Some(event))) => {
            let _ = state.broadcast.send(BroadcastMsg {
                channel_id: Some(request.channel_id),
                exclude_session: Some(sid.into()),
                target_session_id: None,
                data: encode_packet(PacketId::ForumChanged, 0, &to_payload(&event)),
            });
        }
        Ok(Ok(None)) => {}
        Ok(Err((code, error))) => {
            result.error_code = code as u32;
            result.error = error.into();
        }
        Err(error) => {
            tracing::warn!(%error,"forum operation failed");
            result.error_code = proto::ErrorCode::InvalidPacket as u32;
            result.error =
                "forum operation failed or mutation IDs conflict; no unrelated message was changed"
                    .into();
        }
    }
    drop(guard);
    send(stream, seq, result).await
}
async fn send(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    seq: &mut u32,
    result: ForumResult,
) -> Result<()> {
    io::send_frame(stream, PacketId::ForumResult, seq, &to_payload(&result)).await
}

/// Topic/reply content must remain hidden if access/subscription is revoked while queued.
pub async fn may_deliver(state: &State, sid: &str, payload: &[u8]) -> bool {
    let Ok(event) = ForumChanged::decode(payload) else {
        return false;
    };
    let _guard = state.access.read().await;
    let Some(session) = session::get(&state.sessions, sid).await else {
        return false;
    };
    let Some(channel) = channels::get_channel(&state.channels, &event.channel_id).await else {
        return false;
    };
    matches!(
        authorize(state, &session, &channel, false).await,
        Ok(Ok(()))
    )
}
