use super::{
    Arc, AsyncRead, AsyncWrite, AtomicUsize, BroadcastMsg, ConnGuard, Result, State, TcpListener,
    channels, debug, error, handler, info, net, session, tls, warn,
};
use crate::proto::v5::{PresenceActivityType, PresenceEvent, PresenceInfo, PresenceStatus};

/// Grace period for the first byte of a connection. A TLS client speaks immediately;
/// an LNEx v2 client waits for the server HELLO and gets the explicit upgrade error.
const FIRST_BYTE_GRACE: std::time::Duration = std::time::Duration::from_secs(2);
const TLS_HANDSHAKE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

pub(super) async fn run_tls(
    listener: TcpListener,
    tls_config: Arc<rustls::ServerConfig>,
    state: State,
    max_connections: Option<usize>,
    conn_count: Arc<AtomicUsize>,
) -> Result<()> {
    let acceptor = tokio_rustls::TlsAcceptor::from(tls_config);

    loop {
        match listener.accept().await {
            Ok((stream, addr)) => {
                let current = conn_count.load(std::sync::atomic::Ordering::Relaxed);
                if let Some(limit) = max_connections
                    && current >= limit
                {
                    warn!("connection rejected from {addr}: at max_connections ({limit})");
                    drop(stream);
                    continue;
                }
                conn_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                info!("connection from {addr}");
                state.metrics.inc(&state.metrics.connections_total);
                let s = state.clone();
                let acceptor = acceptor.clone();
                let conn_count_clone = conn_count.clone();
                tokio::spawn(async move {
                    let _guard = ConnGuard(conn_count_clone);
                    let mut stream = stream;
                    if !tls::looks_like_tls(&mut stream, FIRST_BYTE_GRACE).await {
                        s.metrics.inc(&s.metrics.auth_failures);
                        debug!("{addr} rejected: not a TLS 1.3 client");
                        return;
                    }
                    let accepted = tokio::time::timeout(TLS_HANDSHAKE_TIMEOUT, async {
                        let tls_stream = acceptor.accept(stream).await?;
                        let binding = tls::channel_binding(tls_stream.get_ref().1)?;
                        anyhow::Ok((tls_stream, binding))
                    })
                    .await;
                    match accepted {
                        Ok(Ok((tls_stream, binding))) => {
                            if let Err(e) = handle(tls_stream, addr, s, binding).await {
                                debug!("{addr} closed: {e}");
                            }
                        }
                        Ok(Err(e)) => {
                            s.metrics.inc(&s.metrics.auth_failures);
                            warn!("TLS handshake from {addr} failed: {e}");
                        }
                        Err(_) => warn!("TLS handshake from {addr} timed out"),
                    }
                });
            }
            Err(e) => error!("accept: {e}"),
        }
    }
}

pub(super) async fn handle<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(
    mut stream: S,
    addr: std::net::SocketAddr,
    state: State,
    binding: [u8; tls::BINDING_LEN],
) -> Result<()> {
    let mut seq = 0u32;
    let sess = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        net::handshake::run(&mut stream, addr, &state, &mut seq, &binding),
    )
    .await??;
    let sid = sess.session_id.clone();
    state
        .sessions_count
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut bcast_rx = state.broadcast.subscribe();

    let result =
        handler::run_session(&mut stream, addr, &mut seq, &sid, &state, &mut bcast_rx).await;
    if result.is_err() {
        let frame = crate::proto::v5::ServerFrame {
            request_id: 0,
            body: Some(crate::proto::v5::server_frame::Body::Disconnect(
                crate::proto::v5::Disconnect {
                    reason: "session closed".into(),
                },
            )),
        };
        let _ = net::io::send_server_frame(&mut stream, &frame).await;
    }

    let _cleanup_guard = state.access.write().await;
    let user_id = session::get(&state.sessions, &sid)
        .await
        .map(|s| s.user_id.clone());

    let another_device_session = state
        .sessions
        .read()
        .await
        .values()
        .any(|other| other.session_id != sid && Some(&other.user_id) == user_id.as_ref());
    if let Some(ref uid) = user_id
        && !another_device_session
    {
        state.presences.write().await.insert(
            uid.clone(),
            PresenceInfo {
                user_id: uid.clone(),
                nickname: String::new(),
                status: PresenceStatus::Offline as i32,
                activity_type: PresenceActivityType::Unspecified as i32,
                activity_text: None,
            },
        );
        let _ = state
            .storage
            .save_presence(uid, "", "OFFLINE", None, None)
            .await;
        let event = PresenceEvent {
            user_id: uid.clone(),
            nickname: String::new(),
            status: PresenceStatus::Offline as i32,
            activity_type: PresenceActivityType::Unspecified as i32,
            activity_text: None,
        };
        let _ = state.broadcast.send(BroadcastMsg {
            channel_id: None,
            exclude_session: Some(sid.clone()),
            target_session_id: None,
            data: crate::net::outbound::ServerMessage::PresenceEvent(event),
        });
    }

    if let Some(sess) = session::get(&state.sessions, &sid).await {
        for ch in [sess.channel_id, sess.voice_channel_id]
            .into_iter()
            .flatten()
        {
            let is_voice = channels::get_channel(&state.channels, &ch)
                .await
                .is_some_and(|c| c.kind == channels::ChannelKind::Voice);
            channels::leave(&state.channels, &ch, &sid).await;
            handler::channel::broadcast_leave(&state, &ch, &sid).await;
            if is_voice
                && let Some(tx) = &state.voice_member_tx
                && let Some(ref uid) = user_id
            {
                let _ = tx.send(
                    serde_json::json!({"type":"leave","session_id":sid,"channel_id":ch,"user_id":uid}).to_string(),
                );
            }
        }
    }
    state.media.revoke(&state, &sid).await;
    session::remove(&state.sessions, &sid).await;
    state
        .sessions_count
        .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    state.rate_limiter.remove(&sid);
    state.profile_rate_limiter.remove(&sid);
    debug!("{addr} cleaned up");
    result
}
