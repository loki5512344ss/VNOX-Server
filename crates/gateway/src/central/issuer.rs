//! Stable local issuer identity for embedded Central mode.
//!
//! Mirrors the Hub issuer storage format (`crates/hub/src/infra/identity.rs`) so a
//! node can later be promoted to an external-style issuer without a migration:
//! same `issuer.json` shape, private key file 0600, directory 0700.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use ed25519_dalek::{Signer, SigningKey, Verifier};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredIdentity {
    version: u32,
    issuer_id: String,
    secret_key: String,
    public_key: String,
}

/// Local issuer: signs account admission claims for embedded mode.
#[derive(Debug)]
pub struct Issuer {
    signing_key: SigningKey,
    pub id: Uuid,
    pub public_key: String,
}

impl Issuer {
    /// Sign account admission claims; domain separator matches the external Hub.
    pub fn sign_account_claims(&self, claims: &[u8]) -> Vec<u8> {
        let mut transcript = b"VNOX-CENTRAL-ACCOUNT-v1\0".to_vec();
        transcript.extend_from_slice(claims);
        self.signing_key.sign(&transcript).to_bytes().to_vec()
    }

    /// Verify a proof against this issuer's public key (used by tests and self-checks).
    pub fn verify_account_claims(&self, claims: &[u8], signature: &[u8]) -> bool {
        let mut transcript = b"VNOX-CENTRAL-ACCOUNT-v1\0".to_vec();
        transcript.extend_from_slice(claims);
        let signature = match ed25519_dalek::Signature::try_from(signature) {
            Ok(s) => s,
            Err(_) => return false,
        };
        self.signing_key
            .verifying_key()
            .verify(&transcript, &signature)
            .is_ok()
    }

    /// Load the issuer from `<dir>/issuer.json`, creating it on first start.
    pub fn load_or_create(dir: &Path) -> Result<Self> {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(dir)
            .context("creating embedded Central directory")?;
        check_private_directory(dir)?;
        let path = dir.join("issuer.json");
        if path.exists() {
            Self::load(&path)
        } else {
            Self::create(&path)
        }
    }

    fn load(path: &Path) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .open(path)
            .context("opening embedded issuer identity")?;
        check_private_permissions(&file)?;
        if file.metadata()?.len() > 4096 {
            bail!("embedded issuer identity exceeds the expected size");
        }
        let stored: StoredIdentity =
            serde_json::from_reader(file).context("parsing embedded issuer identity")?;
        if stored.version != 1 {
            bail!("unsupported embedded issuer identity version");
        }
        let secret_bytes = hex::decode(&stored.secret_key).context("decoding issuer secret key")?;
        let signing_key = SigningKey::try_from(secret_bytes.as_slice())
            .map_err(|_| anyhow::anyhow!("invalid issuer secret key"))?;
        let public = hex::encode(signing_key.verifying_key().as_bytes());
        if public != stored.public_key {
            bail!("embedded issuer public key does not match the secret key");
        }
        Ok(Self {
            signing_key,
            id: Uuid::parse_str(&stored.issuer_id).context("parsing issuer UUID")?,
            public_key: public,
        })
    }

    fn create(path: &Path) -> Result<Self> {
        let signing_key = SigningKey::generate(&mut rand::rng());
        let stored = StoredIdentity {
            version: 1,
            issuer_id: Uuid::new_v4().to_string(),
            secret_key: hex::encode(signing_key.as_bytes()),
            public_key: hex::encode(signing_key.verifying_key().as_bytes()),
        };
        let json = serde_json::to_vec_pretty(&stored)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(path)
            .context("creating embedded issuer identity")?;
        file.write_all(&json)?;
        file.sync_all()?;
        Ok(Self {
            signing_key,
            id: Uuid::parse_str(&stored.issuer_id).context("parsing issuer UUID")?,
            public_key: stored.public_key.clone(),
        })
    }

    /// Directory containing the identity file.
    pub fn directory_of(data_dir: &Path) -> PathBuf {
        data_dir.join("central")
    }
}

fn check_private_directory(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::metadata(dir)?;
        anyhow::ensure!(
            meta.mode() & 0o077 == 0,
            "embedded Central directory must not be group/world accessible"
        );
    }
    Ok(())
}

fn check_private_permissions(file: &std::fs::File) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata()?;
        anyhow::ensure!(
            meta.mode() & 0o077 == 0,
            "embedded issuer identity file must not be group/world accessible"
        );
    }
    Ok(())
}
