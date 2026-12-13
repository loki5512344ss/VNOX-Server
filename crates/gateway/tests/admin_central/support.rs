//! Shared harness for embedded Central admin API tests: builds the real admin
//! router (`vnox_gateway::admin::app`) over a temp SQLite database and a temp
//! embedded issuer, then drives it in-process with tower `oneshot`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Request, StatusCode};
use tower::util::ServiceExt;
use vnox_gateway::admin::metrics::Metrics;
use vnox_gateway::admin::{AdminState, app};
use vnox_gateway::bootstrap::server_identity::ServerIdentity;
use vnox_gateway::central::Issuer;
use vnox_gateway::domain::storage::Storage;
use vnox_gateway::domain::{channels, config, session};
use vnox_gateway::net::state::State;

pub const TOKEN: &str = "test-admin-token-0123456789abcdef0123456789abcdef";

pub struct Harness {
    pub app: Router,
    pub storage: Arc<Storage>,
    pub issuer: Arc<Issuer>,
    pub data_dir: PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data_dir);
    }
}

fn config_toml(data_dir: &Path, central_section: &str) -> String {
    format!(
        "[node]\nname = \"test\"\naddress = \"127.0.0.1:7600\"\n\
         [gateway]\nbind = \"127.0.0.1:7600\"\n\
         [voice]\nbind = \"127.0.0.1:7602\"\n\
         [storage]\ndata_dir = \"{}\"\n\
         {}\n",
        data_dir.display(),
        central_section
    )
}

/// Embedded mode with admin token (the normal admin API configuration).
pub async fn harness_embedded() -> Harness {
    build(
        &format!("[central]\nmode = \"embedded\"\nadmin_token = \"{TOKEN}\"\n"),
        true,
    )
    .await
}

/// Embedded mode but no admin_token: admin routes must 404.
pub async fn harness_embedded_no_token() -> Harness {
    build("[central]\nmode = \"embedded\"\n", true).await
}

/// External mode (default): admin routes must 404 even with a token.
pub async fn harness_external() -> Harness {
    build("", false).await
}

async fn build(central_section: &str, with_issuer: bool) -> Harness {
    let data_dir =
        std::env::temp_dir().join(format!("vnox-admin-central-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&data_dir).unwrap();
    let db_path = data_dir.join("test.db");
    let text = config_toml(&data_dir, central_section);
    let parsed: config::Config = config::parse_config(&text).unwrap();
    let storage = Arc::new(
        Storage::connect_sqlite(&db_path.to_string_lossy())
            .await
            .unwrap(),
    );
    let identity = Arc::new(ServerIdentity::load_or_generate(&data_dir).unwrap());
    let (tx, _) = tokio::sync::broadcast::channel(16);
    let mut state = State::new(
        session::new_store(),
        channels::new_store(),
        storage.clone(),
        Arc::new(parsed),
        identity,
        tx,
        Metrics::new(),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        None,
    );
    let issuer = Arc::new(Issuer::load_or_create(&Issuer::directory_of(&data_dir)).unwrap());
    if with_issuer {
        state.central_issuer = Some(issuer.clone());
    }
    let admin_state = AdminState {
        started_at: std::time::Instant::now(),
        node_name: "test".into(),
        node_address: "127.0.0.1:7600".into(),
        private_mode: true,
        metrics: Metrics::new(),
        sessions_count: Arc::new(AtomicUsize::new(0)),
        channels_count: Arc::new(AtomicUsize::new(0)),
    };
    Harness {
        app: app(admin_state, state),
        storage,
        issuer,
        data_dir,
    }
}

pub async fn call(
    app: Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> (StatusCode, HeaderMap, Bytes) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header("authorization", format!("Bearer {t}"));
    }
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    let body = match body {
        Some(b) => Body::from(b.to_string()),
        None => Body::empty(),
    };
    let res = app.oneshot(builder.body(body).unwrap()).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = axum::body::to_bytes(res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (status, headers, bytes)
}

pub fn body_json(bytes: &Bytes) -> serde_json::Value {
    serde_json::from_slice(bytes).unwrap()
}
