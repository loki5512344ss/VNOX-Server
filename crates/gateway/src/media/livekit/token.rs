//! LiveKit AccessToken issuance (HS256 JWT) per docs/02-protocol/livekit-token.md.
//!
//! Grants are minimal by contract: `roomJoin` for one room, `canPublish` /
//! `canSubscribe` derived from channel rights, `canPublishData = false`,
//! microphone source only, short TTL (issue window, not call duration).
use anyhow::{Result, bail};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::Serialize;

/// Token issue window in seconds (not the call duration; LiveKit refreshes
/// tokens of connected participants itself).
pub const TOKEN_TTL_SECS: u64 = 60;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VideoGrant {
    room_join: bool,
    room: String,
    can_publish: bool,
    can_subscribe: bool,
    can_publish_data: bool,
    can_publish_sources: Vec<String>,
}

#[derive(Serialize)]
struct AccessTokenClaims {
    iss: String,
    sub: String,
    iat: u64,
    nbf: u64,
    exp: u64,
    video: VideoGrant,
}

/// Sign a one-room LiveKit access token. `now` is unix seconds; the token is
/// valid for [`TOKEN_TTL_SECS`] from `now`. Returns `(jwt, expires_at)`.
pub fn issue(
    api_key: &str,
    api_secret: &str,
    room: &str,
    participant_identity: &str,
    can_publish: bool,
    can_subscribe: bool,
    now: u64,
) -> Result<(String, u64)> {
    if room.is_empty() || room.len() > 256 {
        bail!("room name must be 1-256 characters");
    }
    if participant_identity.is_empty() || participant_identity.len() > 256 {
        bail!("participant identity must be 1-256 characters");
    }
    let expires_at = now
        .checked_add(TOKEN_TTL_SECS)
        .ok_or_else(|| anyhow::anyhow!("token expiry overflow"))?;
    let claims = AccessTokenClaims {
        iss: api_key.to_owned(),
        sub: participant_identity.to_owned(),
        iat: now,
        nbf: now,
        exp: expires_at,
        video: VideoGrant {
            room_join: true,
            room: room.to_owned(),
            can_publish,
            can_subscribe,
            can_publish_data: false,
            can_publish_sources: vec!["microphone".to_owned()],
        },
    };
    let header = Header::new(Algorithm::HS256);
    let token = jsonwebtoken::encode(
        &header,
        &claims,
        &EncodingKey::from_secret(api_secret.as_bytes())?,
    )?;
    Ok((token, expires_at))
}

#[cfg(test)]
#[path = "../../../tests/unit/media/livekit_token.rs"]
mod tests;
