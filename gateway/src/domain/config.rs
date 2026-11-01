use anyhow::Result;
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
pub struct Config {
    pub node: NodeConfig,
    pub gateway: GatewayConfig,
    pub voice: VoiceConfig,
    pub storage: StorageConfig,
    #[serde(default)]
    pub server: ServerConfig,
    pub federation: Option<FederationConfig>,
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
pub struct NodeConfig {
    pub name: String,
    pub address: String,
}

#[derive(Debug, Deserialize)]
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
pub struct VoiceConfig {
    pub bind: String,
}

#[derive(Debug, Deserialize)]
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

    let config: Config =
        toml::from_str(&text).map_err(|e| anyhow::anyhow!("invalid config: {e}"))?;
    config.gateway.validate_admin_accounts()?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gateway(extra: &str) -> GatewayConfig {
        toml::from_str(&format!("bind = \"127.0.0.1:0\"\n{extra}")).unwrap()
    }

    #[test]
    fn node_admin_allowlist_accepts_only_explicit_non_nil_account_uuids() {
        let none = gateway("");
        none.validate_admin_accounts().unwrap();
        assert!(!none.is_node_admin("nick"));
        for invalid in [
            "nickname".to_owned(),
            "a".repeat(64),
            uuid::Uuid::nil().to_string(),
        ] {
            assert!(
                gateway(&format!("admin_account_ids = [\"{invalid}\"]"))
                    .validate_admin_accounts()
                    .is_err()
            );
        }
        let account = uuid::Uuid::new_v4();
        let valid = gateway(&format!("admin_account_ids = [\"{account}\"]"));
        valid.validate_admin_accounts().unwrap();
        assert!(valid.is_node_admin(&account.to_string()));
        assert!(!valid.is_node_admin(&uuid::Uuid::new_v4().to_string()));
        assert!(
            gateway(&format!(
                "admin_account_ids = [\"{account}\",\"{account}\"]"
            ))
            .validate_admin_accounts()
            .is_err()
        );
    }
    #[test]
    fn tls_defaults_to_generated_certificate() {
        gateway("").validate_tls().unwrap();
    }

    #[test]
    fn plaintext_opt_out_is_a_startup_error() {
        let error = gateway("tls_enabled = false").validate_tls().unwrap_err();
        assert!(error.to_string().contains("TLS 1.3"));
        gateway("tls_enabled = true").validate_tls().unwrap();
    }

    #[test]
    fn certificate_and_key_must_be_configured_together() {
        assert!(gateway("tls_cert_path = \"c.pem\"").validate_tls().is_err());
        assert!(gateway("tls_key_path = \"k.pem\"").validate_tls().is_err());
        gateway("tls_cert_path = \"c.pem\"\ntls_key_path = \"k.pem\"")
            .validate_tls()
            .unwrap();
    }
}
