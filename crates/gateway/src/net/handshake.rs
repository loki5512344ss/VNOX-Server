use anyhow::Result;
use prost::Message;
use tokio::io::{AsyncRead, AsyncWrite};
use tracing::{debug, info, warn};

use crate::{
    domain::{auth, session},
    net::io,
    net::state::State,
    proto::{self, AuthPayload, HelloPayload, PacketId, SessionPayload, to_payload},
};

/// LNEx protocol version. v4 requires a Central account inside TLS 1.3 (see `docs/02-protocol/tls.md`).
pub const LNEX_VERSION: &str = "v4";

const SERVER_HELLO_CONTEXT: &[u8] = b"VNOX-LNEx-v4-server-hello\0";
const CLIENT_AUTH_CONTEXT: &[u8] = b"VNOX-LNEx-v4-client-auth\0";

/// Bytes the server identity signs: context, TLS exporter, HELLO without its signature.
pub fn server_hello_transcript(binding: &[u8], unsigned_hello: &[u8]) -> Vec<u8> {
    let mut out = SERVER_HELLO_CONTEXT.to_vec();
    out.extend_from_slice(binding);
    out.extend_from_slice(unsigned_hello);
    out
}

/// Bytes the client identity signs: context, TLS exporter, the signed HELLO, AUTH without
/// its signature. The exporter makes the signature valid for this TLS connection only.
pub fn client_auth_transcript(
    binding: &[u8],
    signed_hello: &[u8],
    unsigned_auth: &[u8],
) -> Vec<u8> {
    let mut out = CLIENT_AUTH_CONTEXT.to_vec();
    out.extend_from_slice(binding);
    out.extend_from_slice(&(signed_hello.len() as u32).to_be_bytes());
    out.extend_from_slice(signed_hello);
    out.extend_from_slice(unsigned_auth);
    out
}

/// Run HELLO, AUTH, SESSION inside an established TLS 1.3 connection.
///
/// `binding` is the TLS exporter value of this connection; both signatures cover it.
pub async fn run(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    addr: std::net::SocketAddr,
    state: &State,
    seq: &mut u32,
    binding: &[u8],
) -> Result<session::Session> {
    // HELLO: server key, challenge, privacy mode, signature bound to this TLS connection.
    let challenge = auth::new_challenge();
    let private_mode = state.config.is_private();
    let mut hello = HelloPayload {
        lnex_version: LNEX_VERSION.into(),
        server_pubkey: hex::decode(state.server_identity.pubkey_hex())?,
        challenge_nonce: challenge.to_vec(),
        node_name: state.node_settings.read().await.0.clone(),
        private_mode,
        server_signature: Vec::new(),
    };
    let hello_transcript = server_hello_transcript(binding, &hello.encode_to_vec());
    hello.server_signature = state.server_identity.sign(&hello_transcript);
    io::send_packet(stream, PacketId::Hello, seq, &to_payload(&hello)).await?;
    debug!("{addr} HELLO sent");

    // AUTH
    let (hdr, payload) = io::read_packet(stream).await?;
    if PacketId::from_u16(hdr.packet_id) != Some(PacketId::Auth) || hdr.sequence != 0 {
        io::send_error(
            stream,
            seq,
            proto::ErrorCode::InvalidPacket,
            "expected AUTH",
        )
        .await?;
        return Err(anyhow::anyhow!("expected AUTH"));
    }

    let msg = AuthPayload::decode(payload.as_slice())?;
    if msg.lnex_version != LNEX_VERSION {
        io::send_error(
            stream,
            seq,
            proto::ErrorCode::VersionMismatch,
            "unsupported version: LNEx v4 required",
        )
        .await?;
        return Err(anyhow::anyhow!("version mismatch"));
    }
    anyhow::ensure!(
        !msg.nickname.trim().is_empty() && msg.nickname.chars().count() <= 64,
        "invalid nickname"
    );
    debug!("{addr} AUTH received");

    let pubkey: [u8; 32] = msg.client_pubkey.as_slice().try_into()?;
    let sig: [u8; 64] = msg.signature.as_slice().try_into()?;

    let mut auth_without_signature = msg.clone();
    auth_without_signature.signature.clear();
    let auth_transcript = client_auth_transcript(
        binding,
        &hello.encode_to_vec(),
        &auth_without_signature.encode_to_vec(),
    );
    if let Err(e) = auth::verify_auth(&auth_transcript, &pubkey, &sig) {
        warn!("{addr} auth failed: {e}");
        state.metrics.inc(&state.metrics.auth_failures);
        io::send_error(
            stream,
            seq,
            proto::ErrorCode::AuthFailed,
            "invalid signature",
        )
        .await?;
        return Err(anyhow::anyhow!("auth failed"));
    }

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;
    let account = match crate::domain::account::verify(
        &msg.account_proof,
        &pubkey,
        state.trust_anchor().as_ref(),
        now,
    ) {
        Ok(account) => account,
        Err(error) => {
            warn!("{addr} Central account admission failed: {error}");
            state.metrics.inc(&state.metrics.auth_failures);
            io::send_error(
                stream,
                seq,
                proto::ErrorCode::AuthFailed,
                "Central account sign-in required; sign in again in the desktop client",
            )
            .await?;
            return Err(anyhow::anyhow!("Central account admission failed"));
        }
    };

    if state
        .storage
        .is_banned(&hex::encode(&msg.client_pubkey))
        .await?
    {
        state.metrics.inc(&state.metrics.auth_failures);
        io::send_error(stream, seq, proto::ErrorCode::AuthFailed, "banned").await?;
        return Err(anyhow::anyhow!("banned"));
    }

    state
        .storage
        .upsert_user(&hex::encode(&msg.client_pubkey), &msg.nickname)
        .await?;

    // SESSION
    let mut sess = session::create(
        &state.sessions,
        hex::encode(&msg.client_pubkey),
        msg.nickname.clone(),
    )
    .await;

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
    let sp = SessionPayload {
        live_profiles: true,
        node_settings: true,
        channel_structure: true,
        forums: true,
        lnex_phase1: true,
        livekit_voice_v1: state.config.livekit.active().is_some(),
        node_admin: state.config.gateway.is_node_admin(&sess.account_id)
            || state
                .storage
                .is_central_admin(&sess.account_id)
                .await
                .unwrap_or(false),
        session_id: sess.session_id.clone(),
        token: sess.token.clone(),
        expires_at,
    };
    io::send_packet(stream, PacketId::Session, seq, &to_payload(&sp)).await?;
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
