use super::*;
use crate::{
    admin::metrics::Metrics,
    bootstrap::server_identity::ServerIdentity,
    domain::{
        channels::{self, ChannelKind},
        config::parse_config,
        session,
        storage::Storage,
    },
    net::{
        outbound::{MessageSink, ServerMessage},
        state::State,
    },
    proto::{ClientFeatures, MediaSessionRequest, media_session_result},
};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use prost::Message;
use serde::Deserialize;
use std::sync::{Arc, Mutex, atomic::AtomicUsize};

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
    video: VideoGrant,
}

fn decode_token(token: &str) -> TokenClaims {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = false;
    decode::<TokenClaims>(
        token,
        &DecodingKey::from_secret(b"devsecret-devsecret-devsecret-00"),
        &validation,
    )
    .expect("decode")
    .claims
}

const LIVEKIT_SECTION: &str = r#"
[livekit]
url = "wss://[2001:db8::1]:7880"
api_key = "devkey"
api_secret = "devsecret-devsecret-devsecret-00"
enabled = true
"#;

struct Collect(Mutex<Vec<ServerMessage>>);

impl MessageSink for Collect {
    async fn send(&mut self, message: ServerMessage) -> anyhow::Result<()> {
        self.0.lock().unwrap().push(message);
        Ok(())
    }
}

async fn fixture(livekit_section: &str) -> (State, String) {
    let text = format!(
        "{}{}",
        include_str!("../../../../../dev/config.toml"),
        livekit_section
    );
    let config = parse_config(&text).expect("config");
    let storage = Storage::connect_sqlite(":memory:").await.expect("storage");
    let identity_dir =
        std::env::temp_dir().join(format!("vnox-livekit-test-{}", uuid::Uuid::new_v4()));
    let identity = ServerIdentity::load_or_generate(&identity_dir).expect("identity");
    std::fs::remove_dir_all(&identity_dir).ok();
    let (broadcast, _) = tokio::sync::broadcast::channel(16);
    let state = State::new(
        session::new_store(),
        channels::new_store(),
        Arc::new(storage),
        Arc::new(config),
        Arc::new(identity),
        broadcast,
        Metrics::new(),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        None,
    );
    let sess = session::create(&state.sessions, "user-1".into(), "Tester".into()).await;
    (state, sess.session_id)
}

async fn admit_voice(state: &State, sid: &str, negotiated: bool) {
    {
        let mut sessions = state.sessions.write().await;
        let s = sessions.get_mut(sid).unwrap();
        s.client_features = ClientFeatures {
            livekit_voice_v1: negotiated,
            ..Default::default()
        };
        s.voice_channel_id = Some("chan-1".into());
    }
    channels::create(&state.channels, "chan-1", "Voice", ChannelKind::Voice, None).await;
    channels::join(&state.channels, "chan-1", sid).await;
}

async fn request(state: &State, sid: &str, channel_id: &str) -> ServerMessage {
    let mut sink = Collect(Mutex::new(Vec::new()));
    let req = MediaSessionRequest {
        request_id: "req-1".into(),
        channel_id: channel_id.into(),
    };
    handle(
        &mut Ctx {
            outbound: &mut sink,
            state,
        },
        sid,
        &req.encode_to_vec(),
    )
    .await
    .expect("handle");
    let messages = sink.0.lock().unwrap();
    assert_eq!(messages.len(), 1);
    messages[0].clone()
}

fn result_of(message: ServerMessage) -> MediaSessionResult {
    match message {
        ServerMessage::MediaSessionResult(r) => r,
        other => panic!("expected MediaSessionResult, got {other:?}"),
    }
}

#[tokio::test]
async fn issues_contract_jwt_when_livekit_is_configured_and_channel_joined() {
    let (state, sid) = fixture(LIVEKIT_SECTION).await;
    admit_voice(&state, &sid, true).await;
    let result = result_of(request(&state, &sid, "chan-1").await);
    assert_eq!(result.request_id, "req-1");
    let media_session_result::Outcome::Result(reply) = result.outcome.unwrap() else {
        panic!("expected a successful reply");
    };
    assert_eq!(reply.channel_id, "chan-1");
    assert_eq!(reply.url, "wss://[2001:db8::1]:7880");
    assert_eq!(reply.room, "voice-chan-1");
    assert_eq!(reply.participant_identity, "user-1");
    assert_eq!(reply.generation, 1);
    assert!(reply.expires_at > 0);
    let claims = decode_token(&reply.token);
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

#[tokio::test]
async fn answers_not_supported_without_livekit_config() {
    let (state, sid) = fixture("").await;
    admit_voice(&state, &sid, true).await;
    let result = result_of(request(&state, &sid, "chan-1").await);
    let media_session_result::Outcome::Error(e) = result.outcome.unwrap() else {
        panic!("expected an error outcome");
    };
    assert_eq!(e.code, ERR_NOT_SUPPORTED);
}

#[tokio::test]
async fn requires_negotiated_client_capability() {
    let (state, sid) = fixture(LIVEKIT_SECTION).await;
    admit_voice(&state, &sid, false).await;
    let result = result_of(request(&state, &sid, "chan-1").await);
    let media_session_result::Outcome::Error(e) = result.outcome.unwrap() else {
        panic!("expected an error outcome");
    };
    assert_eq!(e.code, ERR_CAPABILITY_REQUIRED);
}

#[tokio::test]
async fn rejects_requests_for_a_voice_channel_the_session_has_not_joined() {
    let (state, sid) = fixture(LIVEKIT_SECTION).await;
    admit_voice(&state, &sid, true).await;
    let result = result_of(request(&state, &sid, "other-channel").await);
    let media_session_result::Outcome::Error(e) = result.outcome.unwrap() else {
        panic!("expected an error outcome");
    };
    assert_eq!(e.code, ERR_NOT_FOUND);
}

#[tokio::test]
async fn rejects_when_not_in_the_joined_voice_channel() {
    let (state, sid) = fixture(LIVEKIT_SECTION).await;
    // Channel exists and the client negotiated the capability, but the session
    // never joined the voice channel.
    {
        let mut sessions = state.sessions.write().await;
        sessions.get_mut(&sid).unwrap().client_features = ClientFeatures {
            livekit_voice_v1: true,
            ..Default::default()
        };
    }
    channels::create(&state.channels, "chan-1", "Voice", ChannelKind::Voice, None).await;
    let result = result_of(request(&state, &sid, "chan-1").await);
    let media_session_result::Outcome::Error(e) = result.outcome.unwrap() else {
        panic!("expected an error outcome");
    };
    assert_eq!(e.code, ERR_FORBIDDEN);
}

#[tokio::test]
async fn client_sent_result_packet_is_invalid() {
    let (state, sid) = fixture("").await;
    let mut sink = Collect(Mutex::new(Vec::new()));
    crate::handler::dispatch(
        &mut Ctx {
            outbound: &mut sink,
            state: &state,
        },
        &sid,
        crate::proto::PacketId::MediaSessionResult,
        b"{}",
        "127.0.0.1:1".parse().unwrap(),
    )
    .await
    .expect("dispatch");
    let messages = sink.0.lock().unwrap();
    assert_eq!(messages.len(), 1);
    match &messages[0] {
        ServerMessage::Error(e) => {
            assert_eq!(e.code, crate::proto::ErrorCode::InvalidPacket as u32);
        }
        other => panic!("expected Error, got {other:?}"),
    }
}
