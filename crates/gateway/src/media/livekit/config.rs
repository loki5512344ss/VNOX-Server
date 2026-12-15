//! `[livekit]` config section: self-hosted LiveKit endpoint and API credentials.
//!
//! Secrets never belong in git: keep the config file that contains them outside
//! the repository or in a private include, and restrict its permissions.
use anyhow::Result;
use serde::Deserialize;

/// Self-hosted LiveKit endpoint and API credentials.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveKitConfig {
    /// Public WSS endpoint clients connect to, for example
    /// `wss://203.0.113.10:7880` or `wss://[2001:db8::1]:7880`.
    pub url: Option<String>,
    /// LiveKit API key (the JWT `iss` claim).
    pub api_key: Option<String>,
    /// LiveKit API secret used to sign access tokens (HS256). Keep out of git.
    pub api_secret: Option<String>,
    /// Master switch; `false` disables the capability and token issuance.
    #[serde(default)]
    pub enabled: bool,
}

impl LiveKitConfig {
    /// Returns the validated triple when LiveKit voice is active.
    pub fn active(&self) -> Option<(&str, &str, &str)> {
        if !self.enabled {
            return None;
        }
        let (url, api_key, api_secret) = match (&self.url, &self.api_key, &self.api_secret) {
            (Some(u), Some(k), Some(s)) => (u, k, s),
            _ => return None,
        };
        Some((url, api_key, api_secret))
    }

    /// Reject incomplete or unsafe LiveKit configuration at startup.
    pub fn validate(&self) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }
        let Some(url) = &self.url else {
            anyhow::bail!("[livekit] enabled = true requires `url`");
        };
        let Some(api_key) = &self.api_key else {
            anyhow::bail!("[livekit] enabled = true requires `api_key`");
        };
        let Some(api_secret) = &self.api_secret else {
            anyhow::bail!("[livekit] enabled = true requires `api_secret`");
        };
        anyhow::ensure!(
            url.starts_with("wss://") || url.starts_with("ws://"),
            "[livekit] url must start with wss:// (or ws:// for local development)"
        );
        anyhow::ensure!(
            !api_key.is_empty() && api_key.len() <= 256,
            "[livekit] api_key must be 1-256 characters"
        );
        anyhow::ensure!(
            api_secret.len() >= 16,
            "[livekit] api_secret must be at least 16 characters (use a long random value)"
        );
        Ok(())
    }
}
