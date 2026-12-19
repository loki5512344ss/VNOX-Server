use super::*;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VideoGrant {
    room_join: bool,
    room: String,
    can_publish: bool,
    can_subscribe: bool,
    can_publish_data: bool,
    can_publish_sources: Vec<String>,
}

#[derive(Deserialize)]
struct TokenClaims {
    iss: String,
    sub: String,
    iat: u64,
    exp: u64,
    video: VideoGrant,
}

fn decode_token(token: &str, secret: &str) -> jsonwebtoken::errors::Result<TokenClaims> {
    let mut validation = Validation::new(Algorithm::HS256);
    // Tokens are issued with a fixed clock; `exp` is asserted explicitly in each test.
    validation.validate_exp = false;
    decode::<TokenClaims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes())?,
        &validation,
    )
    .map(|data| data.claims)
}

const KEY: &str = "devkey";
const SECRET: &str = "devsecret-devsecret-devsecret-00";

#[test]
fn token_carries_the_contract_grants() {
    let (token, expires_at) = issue(
        KEY,
        SECRET,
        "voice-chan-1",
        "user-1",
        true,
        true,
        1_700_000_000,
    )
    .expect("issue");
    assert_eq!(expires_at, 1_700_000_000 + TOKEN_TTL_SECS);
    let claims = decode_token(&token, SECRET).expect("decode");
    assert_eq!(claims.iss, KEY);
    assert_eq!(claims.sub, "user-1");
    assert_eq!(claims.iat, 1_700_000_000);
    assert_eq!(claims.exp, 1_700_000_000 + TOKEN_TTL_SECS);
    assert!(claims.video.room_join);
    assert_eq!(claims.video.room, "voice-chan-1");
    assert!(claims.video.can_publish);
    assert!(claims.video.can_subscribe);
    assert!(!claims.video.can_publish_data);
    assert_eq!(
        claims.video.can_publish_sources,
        vec!["microphone".to_owned()]
    );
}

#[test]
fn token_ttl_is_sixty_seconds() {
    let (_, expires_at) = issue(KEY, SECRET, "r", "u", true, true, 42).expect("issue");
    assert_eq!(expires_at - 42, 60);
}

#[test]
fn token_rights_follow_channel_permissions() {
    let (token, _) = issue(KEY, SECRET, "r", "u", false, false, 7).expect("issue");
    let claims = decode_token(&token, SECRET).expect("decode");
    assert!(!claims.video.can_publish);
    assert!(!claims.video.can_subscribe);
    // roomJoin stays true: a listen-only participant still joins the room.
    assert!(claims.video.room_join);
}

#[test]
fn token_is_rejected_with_a_wrong_secret() {
    let (token, _) = issue(KEY, SECRET, "r", "u", true, true, 7).expect("issue");
    assert!(decode_token(&token, "another-secret-another-secret").is_err());
}

#[test]
fn token_rejects_empty_room_and_identity() {
    assert!(issue(KEY, SECRET, "", "u", true, true, 7).is_err());
    assert!(issue(KEY, SECRET, "r", "", true, true, 7).is_err());
}
