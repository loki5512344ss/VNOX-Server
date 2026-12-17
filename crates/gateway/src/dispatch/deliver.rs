use crate::{
    domain::session,
    net::{
        outbound::{MessageSink, ServerMessage},
        state::{BroadcastMsg, State},
    },
};
use anyhow::Result;

pub async fn deliver_frame(
    outbound: &mut impl MessageSink,
    session_id: &str,
    msg: &BroadcastMsg,
    state: &State,
) -> Result<()> {
    if msg.exclude_session.as_deref() == Some(session_id)
        || msg
            .target_session_id
            .as_deref()
            .is_some_and(|target| target != session_id)
    {
        return Ok(());
    }
    let allowed = match &msg.data {
        ServerMessage::ChannelCreatedEvent(_) | ServerMessage::ChannelEditedEvent(_) => {
            crate::handler::channel::may_deliver_metadata(state, session_id, &msg.data).await
        }
        ServerMessage::ForumChangedEvent(event) => {
            crate::handler::forum::may_deliver(state, session_id, event).await
        }
        ServerMessage::ProfileUpdatedEvent(event) => {
            crate::handler::profile::may_deliver(state, session_id, event).await
        }
        ServerMessage::MediaEvent(event) => {
            crate::media::may_deliver(state, session_id, event).await
        }
        _ => true,
    };
    if !allowed {
        return Ok(());
    }
    if let Some(ref ch) = msg.channel_id {
        let access = state.access.read().await;
        let in_ch = session::get(&state.sessions, session_id)
            .await
            .is_some_and(|s| {
                s.channel_id.as_deref() == Some(ch.as_str())
                    || s.voice_channel_id.as_deref() == Some(ch.as_str())
            });
        if !in_ch {
            return Ok(());
        }
        drop(access);
    }
    outbound.send(msg.data.clone()).await
}
