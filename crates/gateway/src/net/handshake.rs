//! LNEx v5 handshake: `ServerHello` -> `ClientAuth` -> `Session` inside TLS 1.3.
use crate::{
    domain::{auth, session},
    net::io,
    net::state::State,
    proto::v5::{
        self, Capability, ServerFrame, ServerHello, Session,
        client_frame::Body as ClientBody,
        server_frame::Body as ServerBody,
        transcript::{ClientAuthFields, ServerHelloFields, client_transcript, server_transcript},
    },
};
use anyhow::Result;
use tokio::io::{AsyncRead, AsyncWrite};
use tracing::{debug, info, warn};

/// LNEx protocol version advertised by this server.
pub const LNEX_VERSION: &str = "v5";
/// Inclusive supported protocol version range.
pub const PROTOCOL_MIN: u32 = 5;
pub const PROTOCOL_MAX: u32 = 5;
fn server_capabilities(state: &State) -> Vec<Capability> {
    let mut caps = vec![
        Capability::LiveProfiles,
        Capability::NodeSettings,
        Capability::ChannelStructure,
        Capability::Forums,
        Capability::DeviceDelivery,
    ];
    if state.config.livekit.active().is_some() {
        caps.push(Capability::LivekitVoice);
    }
    caps
}

fn v5_error(code: v5::ErrorCode, message: impl Into<String>) -> v5::Error {
    v5::Error {
        code: code as i32,
        message: message.into(),
        retry_after_ms: 0,
        protocol_min: 0,
        protocol_max: 0,
    }
}
fn unsupported_version() -> v5::Error {
    v5::Error {
        code: v5::ErrorCode::UnsupportedVersion as i32,
        message: format!(
            "unsupported protocol version: update client or server (supported {PROTOCOL_MIN}..={PROTOCOL_MAX})"
        ),
        retry_after_ms: 0,
        protocol_min: PROTOCOL_MIN,
        protocol_max: PROTOCOL_MAX,
    }
}
async fn fail(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    request_id: u64,
    err: v5::Error,
) -> Result<()> {
    io::send_error(stream, request_id, err).await
}
/// Run ServerHello, ClientAuth and Session inside an established TLS 1.3 connection.
///
/// `binding` is the TLS exporter value of this connection; both signatures cover it.
pub async fn run(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    addr: std::net::SocketAddr,
    state: &State,
    seq: &mut u32,
    binding: &[u8],
) -> Result<session::Session> {
    let _ = seq;
    let challenge = auth::new_challenge();
    let offered = server_capabilities(state);
    let server_pubkey = hex::decode(state.server_identity.pubkey_hex())?;
    let node_name = state.node_settings.read().await.0.clone();
    let private_mode = state.config.is_private();
    let transcript = server_transcript(
        binding,
        &ServerHelloFields {
            protocol_min: PROTOCOL_MIN,
            protocol_max: PROTOCOL_MAX,
            capabilities: &offered,
            node_name: &node_name,
            private_mode,
            server_pubkey: &server_pubkey,
            challenge: &challenge,
        },
    );
    let signature = state.server_identity.sign(&transcript);
    let hello = ServerHello {
        protocol_min: PROTOCOL_MIN,
        protocol_max: PROTOCOL_MAX,
        capabilities: v5::codes::capability_numbers(&offered),
        node_name,
        private_mode,
        server_pubkey: server_pubkey.clone(),
        challenge: challenge.to_vec(),
        signature: signature.clone(),
    };
    io::send_server_frame(
        stream,
        &ServerFrame {
            request_id: 0,
            body: Some(ServerBody::ServerHello(hello)),
        },
    )
    .await?;
    debug!("{addr} SERVER_HELLO sent");
    let frame = io::read_client_frame(stream).await?;
    let request_id = frame.request_id;
    if request_id == 0 {
        fail(
            stream,
            0,
            v5_error(v5::ErrorCode::InvalidRequest, "request_id must be nonzero"),
        )
        .await?;
        return Err(anyhow::anyhow!("zero request id in handshake"));
    }
    let Some(ClientBody::ClientAuth(auth)) = frame.body else {
        fail(
            stream,
            request_id,
            v5_error(v5::ErrorCode::InvalidRequest, "expected ClientAuth"),
        )
        .await?;
        return Err(anyhow::anyhow!("expected ClientAuth"));
    };
    debug!("{addr} CLIENT_AUTH received");
    if !(PROTOCOL_MIN..=PROTOCOL_MAX).contains(&auth.protocol_version) {
        fail(stream, request_id, unsupported_version()).await?;
        return Err(anyhow::anyhow!("unsupported protocol version"));
    }
    let nickname = auth.nickname.trim();
    if nickname.is_empty() || nickname.chars().count() > 64 {
        fail(
            stream,
            request_id,
            v5_error(v5::ErrorCode::InvalidRequest, "invalid nickname"),
        )
        .await?;
        return Err(anyhow::anyhow!("invalid nickname"));
    }
    let (Ok(pubkey), Ok(sig)) = (
        <[u8; 32]>::try_from(auth.client_pubkey.as_slice()),
        <[u8; 64]>::try_from(auth.signature.as_slice()),
    ) else {
        fail(
            stream,
            request_id,
            v5_error(
                v5::ErrorCode::InvalidRequest,
                "client key must be 32 bytes and signature 64 bytes",
            ),
        )
        .await?;
        return Err(anyhow::anyhow!("malformed client key or signature"));
    };
    let client_caps = v5::codes::known_capabilities(&auth.capabilities);
    let proof = auth.account_proof.as_slice();
    let auth_transcript = client_transcript(
        binding,
        &server_pubkey,
        &challenge,
        &signature,
        &ClientAuthFields {
            protocol_version: auth.protocol_version,
            capabilities: &client_caps,
            client_pubkey: &pubkey,
            nickname,
            account_proof: proof,
        },
    );
    if let Err(e) = auth::verify_auth(&auth_transcript, &pubkey, &sig) {
        warn!("{addr} auth failed: {e}");
        state.metrics.inc(&state.metrics.auth_failures);
        fail(
            stream,
            request_id,
            v5_error(v5::ErrorCode::AuthFailed, "invalid signature"),
        )
        .await?;
        return Err(anyhow::anyhow!("auth failed"));
    }

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;
    let account =
        match crate::domain::account::verify(proof, &pubkey, state.trust_anchor().as_ref(), now) {
            Ok(account) => account,
            Err(error) => {
                warn!("{addr} Central account admission failed: {error}");
                state.metrics.inc(&state.metrics.auth_failures);
                fail(
                    stream,
                    request_id,
                    v5_error(
                        v5::ErrorCode::AuthFailed,
                        "Central account sign-in required; sign in again in the desktop client",
                    ),
                )
                .await?;
                return Err(anyhow::anyhow!("Central account admission failed"));
            }
        };

    if state.storage.is_banned(&hex::encode(pubkey)).await? {
        state.metrics.inc(&state.metrics.auth_failures);
        fail(
            stream,
            request_id,
            v5_error(v5::ErrorCode::AuthFailed, "banned"),
        )
        .await?;
        return Err(anyhow::anyhow!("banned"));
    }
    state
        .storage
        .upsert_user(&hex::encode(pubkey), nickname)
        .await?;

    let negotiated =
        v5::codes::negotiate(&v5::codes::capability_numbers(&offered), &auth.capabilities);
    let mut sess = session::create(&state.sessions, hex::encode(pubkey), nickname.to_owned()).await;
    sess.capabilities = negotiated.clone();
    sess.client_features = crate::proto::ClientFeatures {
        node_settings: negotiated.contains(&Capability::NodeSettings),
        channel_structure: negotiated.contains(&Capability::ChannelStructure),
        forums: negotiated.contains(&Capability::Forums),
        lnex_phase1: negotiated.contains(&Capability::DeviceDelivery),
        livekit_voice_v1: negotiated.contains(&Capability::LivekitVoice),
    };

    sess.profile_issued_at = account.issued_at;
    sess.account_id = account.account_id;
    sess.nickname = account.display_name.unwrap_or(sess.nickname);
    sess.avatar_url = account
        .avatar_url
        .unwrap_or_else(|| format!("/v1/avatars/default-v2/{}", sess.account_id));
    {
        let mut sessions = state.sessions.write().await;
        if let Some(latest) = sessions
            .values()
            .filter(|s| {
                s.account_id == sess.account_id && s.profile_issued_at > sess.profile_issued_at
            })
            .max_by_key(|s| s.profile_issued_at)
        {
            sess.nickname = latest.nickname.clone();
            sess.avatar_url = latest.avatar_url.clone();
            sess.profile_issued_at = latest.profile_issued_at;
        }
        sessions.insert(sess.session_id.clone(), sess.clone());
    }
    let timeout_secs = state.config.gateway.session_timeout.unwrap_or(600);
    let expires_at = std::time::SystemTime::now()
        .checked_add(std::time::Duration::from_secs(timeout_secs))
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let node_admin = state.config.gateway.is_node_admin(&sess.account_id)
        || state
            .storage
            .is_central_admin(&sess.account_id)
            .await
            .unwrap_or(false);
    let session_frame = Session {
        session_id: sess.session_id.clone(),
        token: sess.token.clone(),
        expires_at,
        node_admin,
        capabilities: v5::codes::capability_numbers(&negotiated),
    };
    io::send_server_frame(
        stream,
        &ServerFrame {
            request_id,
            body: Some(ServerBody::Session(session_frame)),
        },
    )
    .await?;
    info!(
        "{addr} auth ok, nick={} sid={}",
        sess.nickname,
        &sess.session_id[..8]
    );
    Ok(sess)
}

#[cfg(test)]
#[path = "../../tests/unit/net/net_handshake.rs"]
mod tests;
