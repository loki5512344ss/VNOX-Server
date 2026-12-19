//! Account display metadata changes are authorized only by a fresh Central proof.
use crate::{
    domain::{account, session},
    net::state::{BroadcastMsg, State},
    proto::v5::{self, ProfileUpdatedEvent, UpdateProfile, UpdateProfileResult},
};
use anyhow::{Context, Result, ensure};
use prost::Message;
use std::collections::HashMap;

pub async fn handle(
    outbound: &mut impl crate::net::outbound::MessageSink,
    sid: &str,
    request: UpdateProfile,
    state: &State,
) -> Result<()> {
    if !state.profile_rate_limiter.try_consume(sid) {
        return outbound
            .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
                code: v5::ErrorCode::RateLimited as i32,
                message: "profile updates are too frequent".into(),
                retry_after_ms: 0,
                protocol_min: 0,
                protocol_max: 0,
            }))
            .await;
    }
    let result: Result<()> = async {
        ensure!(request.encoded_len() <= 8300, "profile proof is too large");
        apply(state, sid, &request.account_proof).await
    }
    .await;
    if let Err(error) = result {
        tracing::debug!(%error, "rejected signed profile update");
        outbound
            .send(crate::net::outbound::ServerMessage::ErrorV5(v5::Error {
                code: v5::ErrorCode::AuthFailed as i32,
                message: "Central profile proof is invalid or belongs to another account"
                    .into(),
                retry_after_ms: 0,
                protocol_min: 0,
                protocol_max: 0,
            }))
            .await?;
        return Ok(());
    }
    outbound
        .send(crate::net::outbound::ServerMessage::UpdateProfileResult(
            UpdateProfileResult {},
        ))
        .await
}

pub async fn apply(state: &State, sid: &str, proof: &[u8]) -> Result<()> {
    let _access = state.access.write().await;
    let current = session::get(&state.sessions, sid)
        .await
        .context("missing session")?;
    let device: [u8; 32] = hex::decode(&current.user_id)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid device key"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;
    let claims = account::verify(proof, &device, state.trust_anchor().as_ref(), now)?;
    ensure!(
        claims.account_id == current.account_id,
        "profile proof account does not match session"
    );
    let nickname = claims
        .display_name
        .context("signed display name required")?;
    let avatar_url = claims.avatar_url.context("signed avatar path required")?;
    let mut sessions = state.sessions.write().await;
    let newest = sessions
        .values()
        .filter(|s| s.account_id == current.account_id)
        .map(|s| s.profile_issued_at)
        .max()
        .unwrap_or(0);
    if claims.issued_at < newest {
        return Ok(());
    }
    let mut devices: HashMap<String, (bool, Vec<String>)> = HashMap::new();
    for session in sessions
        .values_mut()
        .filter(|s| s.account_id == current.account_id)
    {
        let changed = session.nickname != nickname || session.avatar_url != avatar_url;
        session.nickname = nickname.clone();
        session.avatar_url = avatar_url.clone();
        session.profile_issued_at = claims.issued_at;
        let entry = devices.entry(session.user_id.clone()).or_default();
        entry.0 |= changed;
        entry.1.extend(
            [session.channel_id.clone(), session.voice_channel_id.clone()]
                .into_iter()
                .flatten(),
        );
    }
    drop(sessions);
    for (device, (changed, mut channels)) in devices {
        if !changed {
            continue;
        }
        channels.sort();
        channels.dedup();
        let event = ProfileUpdatedEvent {
            user_id: device,
            account_id: current.account_id.clone(),
            nickname: nickname.clone(),
            avatar_url: avatar_url.clone(),
            issued_at: claims.issued_at,
        };
        for channel in channels {
            let _ = state.broadcast.send(BroadcastMsg {
                channel_id: Some(channel),
                exclude_session: None,
                target_session_id: None,
                data: crate::net::outbound::ServerMessage::ProfileUpdatedEvent(event.clone()),
            });
        }
    }
    Ok(())
}

/// Recheck current visibility when a queued update is delivered after access changes.
pub async fn may_deliver(state: &State, recipient: &str, event: &ProfileUpdatedEvent) -> bool {
    let _access = state.access.read().await;
    let sessions = state.sessions.read().await;
    let Some(recipient) = sessions.get(recipient) else {
        return false;
    };
    if recipient.user_id == event.user_id && recipient.account_id == event.account_id {
        return true;
    }
    sessions.values().any(|subject| {
        subject.user_id == event.user_id
            && subject.account_id == event.account_id
            && [
                subject.channel_id.as_deref(),
                subject.voice_channel_id.as_deref(),
            ]
            .into_iter()
            .flatten()
            .any(|channel| {
                recipient.channel_id.as_deref() == Some(channel)
                    || recipient.voice_channel_id.as_deref() == Some(channel)
            })
    })
}

#[cfg(test)]
#[path = "../../../../tests/handlers/profile/main.rs"]
mod tests;
