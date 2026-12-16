use crate::{admin, bootstrap, domain, handler, net, proto, tls, webhooks};

use anyhow::Result;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tracing::{debug, error, info, warn};

use domain::storage::ChannelCache;
use domain::{channels, config, session, storage};
use net::state::{BroadcastMsg, State, VoiceMemberTx};
use proto::v5::PresenceInfo;

struct ConnGuard(Arc<AtomicUsize>);

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

pub async fn run(cfg: Arc<config::Config>, voice_member_tx: Option<VoiceMemberTx>) -> Result<()> {
    cfg.gateway.validate_tls()?;
    cfg.gateway.validate_admin_accounts()?;
    if cfg.gateway.tls_enabled == Some(true) {
        warn!("gateway.tls_enabled is deprecated: TLS 1.3 is always on, remove the option");
    }
    let private_mode = cfg.is_private();
    if private_mode {
        info!("private mode enabled, federation disabled");
    } else {
        info!("federation enabled");
    }
    info!(
        "VNOX Gateway — node: {} addr: {} bind: {}",
        cfg.node.name, cfg.node.address, cfg.gateway.bind
    );
    let max_connections = cfg.gateway.max_connections;
    let conn_count = Arc::new(AtomicUsize::new(0));
    if let Some(limit) = max_connections {
        info!("max_connections configured: {limit}");
    }
    let storage = match cfg.storage.backend.as_deref().unwrap_or("sqlite") {
        "postgres" => {
            let url = cfg
                .storage
                .postgres_url
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("postgres_url required for postgres backend"))?;
            storage::Storage::connect_postgres(url).await?
        }
        _ => {
            let sqlite = cfg
                .storage
                .sqlite_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "./dev/data/vnox.db".into());
            storage::Storage::connect_sqlite(&sqlite).await?
        }
    };

    let server_identity = Arc::new(
        bootstrap::server_identity::ServerIdentity::load_or_generate(&cfg.storage.data_dir)?,
    );
    let server_pubkey = server_identity.pubkey_hex();
    info!(
        "server identity: {}…",
        &server_pubkey[..8.min(server_pubkey.len())]
    );

    let material = tls::load_material(
        &cfg.gateway,
        &cfg.storage.data_dir,
        &server_identity,
        &cfg.node.address,
    )?;
    info!(
        "TLS 1.3 certificate: {} (SPKI SHA-256 fingerprint {})",
        if material.self_signed {
            "self-signed, key = server identity"
        } else {
            "operator supplied"
        },
        tls::fingerprint_hex(&material.fingerprint)
    );
    if let Err(e) = tls::publish_fingerprint(&cfg.storage.data_dir, &material.fingerprint) {
        warn!("could not write tls/fingerprint.txt: {e}");
    }
    let tls_config = tls::server_config(material)?;

    let (tx, _) = broadcast::channel(256);
    let metrics = admin::metrics::Metrics::new();
    let sessions_count = Arc::new(AtomicUsize::new(0));
    let channels_count = Arc::new(AtomicUsize::new(0));
    let mut state = State::new(
        session::new_store(),
        channels::new_store(),
        Arc::new(storage),
        cfg.clone(),
        server_identity,
        tx,
        metrics.clone(),
        sessions_count.clone(),
        channels_count.clone(),
        voice_member_tx,
    );
    if cfg.central.is_embedded() {
        let issuer = crate::central::Issuer::load_or_create(
            &crate::central::Issuer::directory_of(&cfg.storage.data_dir),
        )?;
        info!(
            "embedded Central enabled — local issuer {} ({})",
            issuer.id, issuer.public_key
        );
        state.central_issuer = Some(Arc::new(issuer));
    }

    state
        .storage
        .load_channels_to_cache(&state.channels)
        .await?;
    if let Some(settings) = state.storage.load_node_settings().await? {
        *state.node_settings.write().await = settings;
    }
    state.webhooks.configure_from_env()?;
    tokio::spawn(webhooks::outgoing::run(state.clone()));

    if let Ok(rows) = state.storage.load_all_presences().await {
        let mut presences = state.presences.write().await;
        for row in rows {
            let status = handler::social::wire::status_from_db(&row.status) as i32;
            let activity_type =
                handler::social::wire::activity_from_db(row.activity_type.as_deref()) as i32;
            presences.insert(
                row.user_id.clone(),
                PresenceInfo {
                    user_id: row.user_id,
                    nickname: row.nickname,
                    status,
                    activity_type,
                    activity_text: row.activity_text,
                },
            );
        }
        info!("loaded {} presences from storage", presences.len());
    }

    let admin_bind = cfg
        .gateway
        .admin_bind
        .clone()
        .unwrap_or_else(|| "0.0.0.0:7601".to_string());
    let admin_state = admin::AdminState {
        started_at: std::time::Instant::now(),
        node_name: cfg.node.name.clone(),
        node_address: cfg.node.address.clone(),
        private_mode,
        metrics: metrics.clone(),
        sessions_count,
        channels_count,
    };
    tokio::spawn(admin::run(admin_bind, admin_state, state.clone()));

    let listener = TcpListener::bind(&cfg.gateway.bind).await?;
    info!("listening on {} (TLS 1.3)", cfg.gateway.bind);
    run_tls(listener, tls_config, state, max_connections, conn_count).await
}

#[path = "../net/listener/accept.rs"]
mod accept;
use accept::run_tls;
