use anyhow::Result;
use serde::{Deserialize, de::DeserializeOwned};
use std::path::PathBuf;

pub use crate::media::livekit::config::LiveKitConfig;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub node: NodeConfig,
    pub gateway: GatewayConfig,
    pub voice: VoiceConfig,
    pub storage: StorageConfig,
    #[serde(default)]
    pub server: ServerConfig,
    pub federation: Option<FederationConfig>,
    #[serde(default)]
    pub central: CentralConfig,
    /// Self-hosted LiveKit server for browser-grade voice (WSS). When unset or
    /// `enabled = false` the gateway does not advertise `livekit_voice_v1` and
    /// answers MediaSessionRequest with a not-supported error.
    #[serde(default)]
    pub livekit: LiveKitConfig,
}

/// Embedded Central mode: the node issues account proofs itself.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CentralConfig {
    /// "external" (default) trusts `[gateway.central_account]`; "embedded" uses the
    /// local issuer key in `<data_dir>/central/`.
    #[serde(default)]
    pub mode: CentralMode,
    /// Bearer token for the embedded admin HTTP API. 32 random bytes, hex or base64.
    /// When unset in embedded mode, admin routes are disabled.
    pub admin_token: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CentralMode {
    #[default]
    External,
    Embedded,
}

impl CentralConfig {
    pub fn is_embedded(&self) -> bool {
        matches!(self.mode, CentralMode::Embedded)
    }
}

impl Config {
    /// Returns `true` when private mode is active — federation disabled,
    /// server is isolated, client shows a "PRIVATE" badge.
    pub fn is_private(&self) -> bool {
        match self.server.mode {
            Some(ref m) => m.is_private(),
            None => self
                .federation
                .as_ref()
                .map(|f| f.is_private())
                .unwrap_or(true),
        }
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    /// Explicit server mode: "private" or "federated".
    /// Overrides `[federation] enabled` when set.
    pub mode: Option<ServerMode>,
}

/// Server isolation mode.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerMode {
    /// Fully isolated — no federation, no node discovery.
    Private,
    /// Can discover, peer, and sync with other VNOX nodes.
    Federated,
}

impl ServerMode {
    pub fn is_private(&self) -> bool {
        matches!(self, ServerMode::Private)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FederationConfig {
    pub enabled: bool,
    /// If true, the server runs in private mode (federation disabled, client shows a badge).
    /// Defaults to the inverse of `enabled` when not set.
    pub private_mode: Option<bool>,
}

impl FederationConfig {
    /// Returns `true` when private mode is active — federation is disabled and the
    /// server does not exchange any data with other nodes.
    pub fn is_private(&self) -> bool {
        self.private_mode.unwrap_or(!self.enabled)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeConfig {
    pub name: String,
    pub address: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GatewayConfig {
    /// Operator-selected Central account UUIDs allowed to manage global node channels.
    #[serde(default)]
    pub admin_account_ids: Vec<String>,
    /// Trusted Central issuer. Missing trust fails closed for every account admission.
    #[serde(default)]
    pub central_account: Option<CentralAccountConfig>,
    pub bind: String,
    pub max_connections: Option<usize>,
    pub session_timeout: Option<u64>,
    /// Bind address for the admin HTTP server (/health, /metrics).
    /// Defaults to "0.0.0.0:7601" when not specified.
    #[serde(default)]
    pub admin_bind: Option<String>,
    /// Per-session chat/DM message rate limit (messages per second).
    /// Defaults to 5.0 when not specified. Set to 0 to disable.
    #[serde(default)]
    pub message_rate_per_sec: Option<f32>,
    /// Burst size for the token bucket (messages allowed in one tick).
    /// Defaults to 10.
    #[serde(default)]
    pub message_rate_burst: Option<u32>,
    /// Deprecated. TLS 1.3 is always on since LNEx v4. `true` is accepted with a warning,
    /// `false` is a startup error because plaintext is no longer supported.
    #[serde(default)]
    pub tls_enabled: Option<bool>,
    /// Path to the TLS certificate chain (PEM, leaf first). Set together with `tls_key_path`.
    /// When both are unset a self-signed certificate is generated in `data_dir/tls/`.
    #[serde(default)]
    pub tls_cert_path: Option<String>,
    /// Path to the TLS private key (PEM).
    #[serde(default)]
    pub tls_key_path: Option<String>,
}

/// Explicit account proof trust anchor; never accepted from a client or discovered over HTTP.
#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct CentralAccountConfig {
    pub issuer: String,
    pub public_key: String,
}

impl GatewayConfig {
    /// Validate the explicit account allowlist before opening the gateway listener.
    pub fn validate_admin_accounts(&self) -> Result<()> {
        anyhow::ensure!(
            self.admin_account_ids.len() <= 256,
            "gateway.admin_account_ids has more than 256 entries"
        );
        let mut seen = std::collections::HashSet::new();
        for account in &self.admin_account_ids {
            let id = uuid::Uuid::parse_str(account).map_err(|_| {
                anyhow::anyhow!("gateway.admin_account_ids must contain Central account UUIDs")
            })?;
            anyhow::ensure!(
                !id.is_nil(),
                "gateway.admin_account_ids cannot contain the nil UUID"
            );
            anyhow::ensure!(
                seen.insert(id),
                "gateway.admin_account_ids contains a duplicate account UUID"
            );
        }
        Ok(())
    }
    /// This capability is tied to the admitted Central subject, never a name or device key.
    pub fn is_node_admin(&self, account_id: &str) -> bool {
        let Ok(account_id) = uuid::Uuid::parse_str(account_id) else {
            return false;
        };
        !account_id.is_nil()
            && self
                .admin_account_ids
                .iter()
                .any(|id| uuid::Uuid::parse_str(id).ok() == Some(account_id))
    }

    /// Reject configurations that would weaken or break the mandatory TLS 1.3 listener.
    pub fn validate_tls(&self) -> Result<()> {
        if self.tls_enabled == Some(false) {
            anyhow::bail!(
                "gateway.tls_enabled = false is no longer supported: LNEx v4 requires TLS 1.3; remove the option"
            );
        }
        if self.tls_cert_path.is_some() != self.tls_key_path.is_some() {
            anyhow::bail!("gateway.tls_cert_path and gateway.tls_key_path must be set together");
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceConfig {
    pub bind: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorageConfig {
    pub data_dir: PathBuf,
    pub backend: Option<String>,
    pub sqlite_path: Option<PathBuf>,
    pub postgres_url: Option<String>,
}

pub fn load() -> Result<Config> {
    let path = std::env::args()
        .skip_while(|a| a != "--config")
        .nth(1)
        .unwrap_or_else(|| "/etc/vnox/config.toml".into());

    let text = std::fs::read_to_string(&path)
        .map_err(|e| anyhow::anyhow!("cannot read config {path}: {e}"))?;

    let config = parse_config(&text)?;
    config.gateway.validate_admin_accounts()?;
    config.livekit.validate()?;
    Ok(config)
}

pub fn parse_config(text: &str) -> Result<Config> {
    let value: toml::Value =
        toml::from_str(text).map_err(|e| anyhow::anyhow!("invalid config: {e}"))?;
    let sections = value
        .as_table()
        .ok_or_else(|| anyhow::anyhow!("invalid config: root must be a table"))?;

    for (section, value) in sections {
        match section.as_str() {
            "node" => validate_section::<NodeConfig>(section, value.clone())?,
            "gateway" => validate_section::<GatewayConfig>(section, value.clone())?,
            "voice" => validate_section::<VoiceConfig>(section, value.clone())?,
            "storage" => validate_section::<StorageConfig>(section, value.clone())?,
            "server" => validate_section::<ServerConfig>(section, value.clone())?,
            "federation" => validate_section::<FederationConfig>(section, value.clone())?,
            "central" => validate_section::<CentralConfig>(section, value.clone())?,
            "livekit" => validate_section::<LiveKitConfig>(section, value.clone())?,
            _ => anyhow::bail!("unknown field `{section}` in root section"),
        }
    }

    let config: Config =
        toml::from_str(text).map_err(|e| anyhow::anyhow!("invalid config: {e}"))?;
    config.livekit.validate()?;
    Ok(config)
}

fn validate_section<T: DeserializeOwned>(section: &str, value: toml::Value) -> Result<()> {
    value
        .try_into::<T>()
        .map(|_| ())
        .map_err(|error| anyhow::anyhow!("invalid config section `[{section}]`: {error}"))
}
#[cfg(test)]
#[path = "../../tests/unit/domain/domain_livekit_config.rs"]
mod livekit_tests;
#[cfg(test)]
#[path = "../../tests/unit/domain/domain_config.rs"]
mod tests;
