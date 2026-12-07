//! Account display metadata changes are authorized only by a fresh Central proof.
use crate::{
    domain::{account, session},
    net::{
        io,
        state::{BroadcastMsg, State},
    },
    proto::{self, PacketId, ProfileUpdate, ProfileUpdated, encode_packet, to_payload},
};
use anyhow::{Context, Result, ensure};
use prost::Message;
use std::collections::HashMap;
use tokio::io::{AsyncRead, AsyncWrite};

pub async fn handle(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    seq: &mut u32,
    sid: &str,
    payload: &[u8],
    state: &State,
) -> Result<()> {
    if !state.profile_rate_limiter.try_consume(sid) {
        return io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&proto::ErrorPayload {
                code: proto::ErrorCode::RateLimited as u32,
                message: "profile updates are too frequent".into(),
            }),
        )
        .await;
    }
    let result: Result<()> = async {
        ensure!(payload.len() <= 8300, "profile proof is too large");
        let update = ProfileUpdate::decode(payload)?;
        apply(state, sid, &update.account_proof).await
    }
    .await;
    if let Err(error) = result {
        tracing::debug!(%error, "rejected signed profile update");
        io::send_frame(
            stream,
            PacketId::Error,
            seq,
            &to_payload(&proto::ErrorPayload {
                code: proto::ErrorCode::AuthFailed as u32,
                message: "Central profile proof is invalid or belongs to another account".into(),
            }),
        )
        .await?;
    }
    Ok(())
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
    let claims = account::verify(
        proof,
        &device,
        state.config.gateway.central_account.as_ref(),
        now,
    )?;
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
        let event = ProfileUpdated {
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
                data: encode_packet(PacketId::ProfileUpdated, 0, &to_payload(&event)),
            });
        }
    }
    Ok(())
}

/// Recheck current visibility when a queued update is delivered after access changes.
pub async fn may_deliver(state: &State, recipient: &str, payload: &[u8]) -> bool {
    let Ok(event) = ProfileUpdated::decode(payload) else {
        return false;
    };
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
