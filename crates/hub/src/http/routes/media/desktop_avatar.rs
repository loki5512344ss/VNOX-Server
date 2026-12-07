//! Desktop avatar mutations require an active enrollment and its device signature.
use super::{allowed_avatar, desktop, failure};
use crate::{auth::store, avatar, web::HubState};
use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{OriginalUri, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use std::sync::Arc;

const SIGN_CONTEXT: &[u8] = b"VNOX-CENTRAL-PROFILE-v1\0";
fn transcript(method: &str, path: &str, timestamp: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = SIGN_CONTEXT.to_vec();
    bytes.extend_from_slice(method.as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(path.as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(timestamp.as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(&Sha256::digest(body));
    bytes
}
fn field<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

pub(super) async fn mutate(
    State(state): State<Arc<HubState>>,
    method: Method,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let profile = uri.path() == "/v1/auth/desktop/profile";
    let Some(secret) = field(&headers, "authorization").and_then(|s| s.strip_prefix("Bearer "))
    else {
        return failure(StatusCode::UNAUTHORIZED, "not_authenticated");
    };
    let Some(public) = field(&headers, "x-vnox-public-key") else {
        return failure(StatusCode::UNAUTHORIZED, "not_authenticated");
    };
    let Some(timestamp) = field(&headers, "x-vnox-timestamp") else {
        return failure(StatusCode::UNAUTHORIZED, "not_authenticated");
    };
    let Some(signature) = field(&headers, "x-vnox-signature") else {
        return failure(StatusCode::UNAUTHORIZED, "not_authenticated");
    };
    if !desktop::secret_shape(secret)
        || !desktop::secret_shape(public)
        || !timestamp
            .parse::<i64>()
            .is_ok_and(|time| store::now().abs_diff(time) <= 60)
    {
        return failure(StatusCode::UNAUTHORIZED, "not_authenticated");
    }
    let key = hex::decode(public)
        .ok()
        .and_then(|v| <[u8; 32]>::try_from(v).ok())
        .and_then(|v| VerifyingKey::from_bytes(&v).ok());
    let signature = hex::decode(signature)
        .ok()
        .and_then(|v| Signature::from_slice(&v).ok());
    let (Some(key), Some(signature)) = (key, signature) else {
        return failure(StatusCode::UNAUTHORIZED, "not_authenticated");
    };
    let refresh_hash = store::hash(secret);
    let row: Result<Option<String>,_> = sqlx::query_scalar("SELECT user_id FROM desktop_devices WHERE refresh_hash=? AND public_key=? AND expires_at>?")
        .bind(&refresh_hash).bind(public).bind(store::now()).fetch_optional(&state.database).await;
    let Ok(Some(user)) = row else {
        return failure(StatusCode::UNAUTHORIZED, "not_authenticated");
    };
    if !(if profile {
        state.auth.allow_profile(&user, &super::client_ip(&headers))
    } else {
        allowed_avatar(&state.auth, &user, &headers)
    }) {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    let Ok(bytes) = to_bytes(
        body,
        if profile {
            1024
        } else {
            avatar::MAX_UPLOAD_BYTES
        },
    )
    .await
    else {
        return failure(StatusCode::PAYLOAD_TOO_LARGE, "too_large");
    };
    if key
        .verify_strict(
            &transcript(method.as_str(), uri.path(), timestamp, &bytes),
            &signature,
        )
        .is_err()
    {
        return failure(StatusCode::UNAUTHORIZED, "not_authenticated");
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Name {
        display_name: String,
    }
    let display_name = if profile {
        let Ok(name) = serde_json::from_slice::<Name>(&bytes) else {
            return failure(StatusCode::BAD_REQUEST, "invalid_request");
        };
        let Some(name) = normalize_name(&name.display_name) else {
            return failure(StatusCode::UNPROCESSABLE_ENTITY, "invalid_display_name");
        };
        Some(name.to_owned())
    } else {
        None
    };
    let png = if profile {
        None
    } else if method == Method::POST {
        if field(&headers, header::CONTENT_TYPE.as_str()) != Some("image/png") {
            return failure(StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_type");
        }
        let Ok(permit) = state.auth.avatar_decoding.clone().try_acquire_owned() else {
            return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
        };
        let result = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            avatar::normalize("image/png", &bytes)
        })
        .await;
        match result {
            Ok(Ok(png)) => Some(png),
            Ok(Err(avatar::AvatarError::UnsupportedType | avatar::AvatarError::TypeMismatch)) => {
                return failure(StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_type");
            }
            Ok(Err(_)) => return failure(StatusCode::UNPROCESSABLE_ENTITY, "invalid_image"),
            Err(_) => return failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
        }
    } else {
        if !bytes.is_empty() {
            return failure(StatusCode::BAD_REQUEST, "invalid_request");
        }
        None
    };
    // Recheck enrollment under the write transaction after expensive decoding. Revocation
    // that committed first must prevent the mutation, not only its response.
    let result: anyhow::Result<bool> = async {
        let mut tx=state.database.begin().await?;
        let valid: bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM desktop_devices WHERE refresh_hash=? AND public_key=? AND user_id=? AND expires_at>?)")
            .bind(&refresh_hash).bind(public).bind(&user).bind(store::now()).fetch_one(&mut *tx).await?;
        if !valid {return Ok(false)}
        if let Some(name)=display_name {
            sqlx::query("UPDATE accounts SET display_name=? WHERE user_id=?").bind(name).bind(&user).execute(&mut *tx).await?;
        } else if let Some(png)=png {
            sqlx::query("INSERT INTO avatars(user_id,id,content_type,bytes,created_at) VALUES(?,?,?,?,?) ON CONFLICT(user_id) DO UPDATE SET id=excluded.id,content_type=excluded.content_type,bytes=excluded.bytes,created_at=excluded.created_at")
                .bind(&user).bind(avatar::content_id(&png)).bind("image/png").bind(png).bind(store::now()).execute(&mut *tx).await?;
        } else {sqlx::query("DELETE FROM avatars WHERE user_id=?").bind(&user).execute(&mut *tx).await?;}
        tx.commit().await?; Ok(true)
    }.await;
    match result {
        Ok(true) => match desktop::account(&state, &user).await {
            Ok(user) => Json(serde_json::json!({"user":user})).into_response(),
            Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
        },
        Ok(false) => failure(StatusCode::UNAUTHORIZED, "not_authenticated"),
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    }
}

fn normalize_name(value: &str) -> Option<&str> {
    if value.chars().any(|c| c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) { return None; }
    let name = value.trim();
    (1..=64).contains(&name.chars().count()).then_some(name)
}
