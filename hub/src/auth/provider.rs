use std::{future::Future, pin::Pin, time::Duration};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::Rng;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;

use super::GitHubConfig;

/// RFC7636 S256 transformation of an ASCII verifier; input validation belongs to exchange.
pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Independently generate a 256-bit CSPRNG verifier and its S256 challenge.
pub fn new_pkce() -> (String, String) {
    let mut bytes = [0; 32];
    rand::rng().fill_bytes(&mut bytes);
    let verifier = URL_SAFE_NO_PAD.encode(bytes);
    (pkce_challenge(&verifier), verifier)
}

#[derive(Clone, Deserialize)]
pub struct GitHubProfile {
    pub id: u64,
    pub login: String,
    pub name: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Debug)]
pub struct ProviderError;
impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GitHub authentication failed")
    }
}
impl std::error::Error for ProviderError {}

pub trait IdentityProvider: Send + Sync {
    fn authorize(&self, state: &str, challenge: &str) -> Url;
    fn identify<'a>(
        &'a self,
        code: &'a str,
        verifier: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<GitHubProfile, ProviderError>> + Send + 'a>>;
}

pub struct GitHubProvider {
    client_id: String,
    client_secret: String,
    callback: Url,
    authorization_url: Url,
    token_url: Url,
    profile_url: Url,
    http: reqwest::Client,
}

impl GitHubProvider {
    /// Production GitHub transport: verified HTTPS only, no proxies or redirects.
    pub fn new(config: &GitHubConfig, origin: &Url) -> anyhow::Result<Self> {
        #[allow(
            deprecated,
            reason = "retain the configured ring backend; PQ migration is separate"
        )]
        let _ = rustls::crypto::ring::default_provider().install_default();
        Self::with_transport(
            config,
            origin,
            reqwest::Client::builder()
                .https_only(true)
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(15))
                .user_agent("Vnox-Central/0.1")
                .build()?,
            Url::parse("https://github.com/login/oauth/authorize")?,
            Url::parse("https://github.com/login/oauth/access_token")?,
            Url::parse("https://api.github.com/user")?,
        )
    }

    /// Trusted transport injection: caller owns endpoint trust, TLS/certificates,
    /// redirects and proxy policy. Request deadlines do not impose those policies.
    pub fn with_transport(
        config: &GitHubConfig,
        origin: &Url,
        http: reqwest::Client,
        authorization_url: Url,
        token_url: Url,
        profile_url: Url,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            client_id: config.client_id.clone(),
            client_secret: config.client_secret.clone(),
            callback: origin.join("/v1/auth/github/callback")?,
            authorization_url,
            token_url,
            profile_url,
            http,
        })
    }
}

impl IdentityProvider for GitHubProvider {
    fn authorize(&self, state: &str, challenge: &str) -> Url {
        let mut url = self.authorization_url.clone();
        url.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", &self.client_id),
            ("redirect_uri", self.callback.as_str()),
            ("state", state),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
        ]);
        url
    }

    fn identify<'a>(
        &'a self,
        code: &'a str,
        verifier: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<GitHubProfile, ProviderError>> + Send + 'a>> {
        Box::pin(async move {
            if code.is_empty()
                || code.len() > 1024
                || !(43..=128).contains(&verifier.len())
                || !verifier
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
            {
                return Err(ProviderError);
            }
            // Deserialize known fields strictly (including duplicates), ignoring extensions.
            #[derive(Deserialize)]
            struct Token {
                access_token: String,
                token_type: String,
                #[serde(default, deserialize_with = "present")]
                error: Option<serde_json::Value>,
            }
            fn present<'de, D: serde::Deserializer<'de>>(
                d: D,
            ) -> Result<Option<serde_json::Value>, D::Error> {
                serde_json::Value::deserialize(d).map(Some)
            }
            let response = self
                .http
                .post(self.token_url.clone())
                .timeout(Duration::from_secs(15))
                .header(reqwest::header::ACCEPT, "application/json")
                .form(&[
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("client_id", self.client_id.as_str()),
                    ("client_secret", self.client_secret.as_str()),
                    ("redirect_uri", self.callback.as_str()),
                    ("code_verifier", verifier),
                ])
                .send()
                .await
                .map_err(|_| ProviderError)?;
            if !response.status().is_success() {
                return Err(ProviderError);
            }
            let token: Token = serde_json::from_slice(&bounded_body(response, 32 * 1024).await?)
                .map_err(|_| ProviderError)?;
            let credential = token.access_token.trim_end_matches('=');
            if token.error.is_some()
                || !token.token_type.eq_ignore_ascii_case("bearer")
                || token.access_token.len() > 8192
                || credential.is_empty()
                || !credential
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~+/".contains(&b))
            {
                return Err(ProviderError);
            }
            let response = self
                .http
                .get(self.profile_url.clone())
                .timeout(Duration::from_secs(15))
                .header(reqwest::header::ACCEPT, "application/vnd.github+json")
                .bearer_auth(&token.access_token)
                .send()
                .await
                .map_err(|_| ProviderError)?;
            if !response.status().is_success() {
                return Err(ProviderError);
            }
            let profile: GitHubProfile =
                serde_json::from_slice(&bounded_body(response, 64 * 1024).await?)
                    .map_err(|_| ProviderError)?;
            if profile.id == 0 || profile.login.is_empty() || profile.login.len() > 100 {
                return Err(ProviderError);
            }
            Ok(profile)
            // Provider tokens are dropped: no permanent storage or forwarding to clients/nodes.
        })
    }
}

async fn bounded_body(
    mut response: reqwest::Response,
    maximum: usize,
) -> Result<Vec<u8>, ProviderError> {
    if response
        .content_length()
        .is_some_and(|length| length > maximum as u64)
    {
        return Err(ProviderError);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ProviderError)? {
        if body.len().saturating_add(chunk.len()) > maximum {
            return Err(ProviderError);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}
