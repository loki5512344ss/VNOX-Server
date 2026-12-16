//! Real topic/reply operations. Forum posts never pass through generic chat mutation APIs.
use crate::{
    domain::{channels, session},
    net::state::{BroadcastMsg, State},
    proto::v5::{ErrorCode, ForumChangedEvent, ForumOperation, ManageForum, ManageForumResult},
};
use anyhow::Result;
use prost::Message;

use crate::handler::content::forum_support::{
    Rejection, author, authorize, invalid, reject, text, uuid,
};

pub async fn handle(
    outbound: &mut impl crate::net::outbound::MessageSink,
    sid: &str,
    request: ManageForum,
    state: &State,
) -> Result<()> {
    if request.encoded_len() > 70 * 1024 {
        return reject(outbound, ErrorCode::InvalidRequest, "invalid forum request").await;
    }
    let mut result = ManageForumResult {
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
    let rejection = if request.channel_id.is_empty() || request.channel_id.len() > 128 {
        Some(invalid("channel_id is required"))
    } else if request.offset > 100_000 {
        Some(invalid("forum offset is too large"))
    } else if operation.is_none() || operation == Some(ForumOperation::Unspecified) {
        Some(invalid("unsupported forum operation"))
    } else {
        match (&session, &channel) {
            (_, None) => Some((ErrorCode::NotFound, "forum not found")),
            (None, _) => Some((ErrorCode::AuthFailed, "session not found")),
            (Some(session), Some(channel)) => {
                authorize(state, session, channel, posting).await?.err()
            }
        }
    };
    if let Some((code, error)) = rejection {
        drop(guard);
        return reject(outbound, code, error).await;
    }
    let Some(session) = session else {
        return Ok(());
    };
    if !state.rate_limiter.try_consume(sid) {
        drop(guard);
        return reject(
            outbound,
            ErrorCode::RateLimited,
            "forum requests are too frequent",
        )
        .await;
    }
    let outcome: Result<std::result::Result<Option<ForumChangedEvent>, Rejection>> = async {
        match operation {
            Some(ForumOperation::List) => {
                let limit = if request.limit == 0 {
                    20
                } else {
                    request.limit.min(50)
                };
                result.topics = state
                    .storage
                    .forum_list(&request.channel_id, request.offset, limit + 1)
                    .await?;
                result.has_more = result.topics.len() > limit as usize;
                result.topics.truncate(limit as usize);
                Ok(Ok(None))
            }
            Some(ForumOperation::Open) => {
                if !uuid(&request.topic_id) {
                    return Ok(Err(invalid("valid topic_id is required")));
                }
                let Some(topic) = state
                    .storage
                    .forum_topic(&request.channel_id, &request.topic_id)
                    .await?
                else {
                    return Ok(Err((ErrorCode::NotFound, "topic not found in this forum")));
                };
                let limit = if request.limit == 0 {
                    50
                } else {
                    request.limit.min(100)
                };
                let posts = state
                    .storage
                    .forum_posts(
                        &request.channel_id,
                        &request.topic_id,
                        request.offset,
                        limit + 1,
                    )
                    .await?;
                let mut bytes = 0;
                let mut count = 0;
                for post in &posts {
                    if count >= limit as usize || bytes + post.encoded_len() > 2 * 1024 * 1024 {
                        break;
                    }
                    bytes += post.encoded_len();
                    count += 1;
                }
                result.has_more = posts.len() > count;
                result.posts = posts.into_iter().take(count).collect();
                result.topics.push(topic);
                Ok(Ok(None))
            }
            Some(ForumOperation::Create) => {
                let title = request.title.trim();
                let content = request.content.trim();
                if !uuid(&request.topic_id)
                    || !uuid(&request.message_id)
                    || title.is_empty()
                    || !text(title, 160, false)
                    || content.is_empty()
                    || content.len() > 64 * 1024
                    || !text(content, 16000, true)
                {
                    return Ok(Err(invalid(
                        "topic/message UUIDs, title (1–160) and body (1–16000 characters, 64 KiB maximum) are required",
                    )));
                }
                let (topic, post) = state
                    .storage
                    .forum_create(
                        &request.topic_id,
                        &request.message_id,
                        &request.channel_id,
                        title,
                        content,
                        &author(&session),
                    )
                    .await?;
                result.topics.push(topic.clone());
                result.posts.push(post.clone());
                Ok(Ok(Some(ForumChangedEvent {
                    channel_id: request.channel_id.clone(),
                    topic: Some(topic),
                    post: Some(post),
                })))
            }
            Some(ForumOperation::Reply) => {
                let content = request.content.trim();
                if !uuid(&request.topic_id)
                    || !uuid(&request.message_id)
                    || content.is_empty()
                    || content.len() > 64 * 1024
                    || !text(content, 16000, true)
                {
                    return Ok(Err(invalid(
                        "topic/message UUIDs and body (1–16000 characters, 64 KiB maximum) are required",
                    )));
                }
                if state
                    .storage
                    .forum_topic(&request.channel_id, &request.topic_id)
                    .await?
                    .is_none()
                {
                    return Ok(Err((ErrorCode::NotFound, "topic not found in this forum")));
                }
                let (topic, post) = state
                    .storage
                    .forum_reply(
                        &request.message_id,
                        &request.channel_id,
                        &request.topic_id,
                        content,
                        &author(&session),
                    )
                    .await?;
                result.topics.push(topic.clone());
                result.posts.push(post.clone());
                Ok(Ok(Some(ForumChangedEvent {
                    channel_id: request.channel_id.clone(),
                    topic: Some(topic),
                    post: Some(post),
                })))
            }
            Some(ForumOperation::Unspecified) | None => {
                Ok(Err(invalid("unsupported forum operation")))
            }
        }
    }
    .await;
    match outcome {
        Ok(Ok(Some(event))) => {
            let _ = state.broadcast.send(BroadcastMsg {
                channel_id: Some(request.channel_id),
                exclude_session: Some(sid.into()),
                target_session_id: None,
                data: crate::net::outbound::ServerMessage::ForumChangedEvent(event),
            });
        }
        Ok(Ok(None)) => {}
        Ok(Err((code, error))) => {
            drop(guard);
            return reject(outbound, code, error).await;
        }
        Err(error) => {
            tracing::warn!(%error, "forum operation failed");
            drop(guard);
            return reject(
                outbound,
                ErrorCode::InvalidRequest,
                "forum operation failed or mutation IDs conflict; no unrelated message was changed",
            )
            .await;
        }
    }
    drop(guard);
    outbound
        .send(crate::net::outbound::ServerMessage::ManageForumResult(
            result,
        ))
        .await
}

/// Topic/reply content must remain hidden if access/subscription is revoked while queued.
pub async fn may_deliver(state: &State, sid: &str, event: &ForumChangedEvent) -> bool {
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
