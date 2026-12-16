use std::sync::{Arc, Mutex};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use vnox_gateway::net::handshake::{LNEX_VERSION, PROTOCOL_MAX, PROTOCOL_MIN};
use vnox_gateway::net::io;
use vnox_gateway::proto::v5::{self, server_frame, ServerFrame};
use vnox_gateway::tls::{ALPN, EXPORTER_LABEL, spki_fingerprint};

struct Server {
    task: tokio::task::JoinHandle<()>,
    port: u16,
    directory: std::path::PathBuf,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn free_port() -> std::io::Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port())
}

async fn start() -> anyhow::Result<Server> {
    let directory = std::env::temp_dir().join(format!("vnox-tls-it-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory)?;
    let port = free_port()?;
    let config = format!(
        r#"
[node]
name = "tls-test"
address = "127.0.0.1"
[gateway]
bind = "127.0.0.1:{port}"
admin_bind = "127.0.0.1:0"
[gateway.central_account]
issuer = "8a1495ae-7174-4d22-94a5-080f61aa1691"
public_key = "{issuer_key}"
[voice]
bind = "127.0.0.1:0"
[storage]
data_dir = "{dir}"
backend = "sqlite"
sqlite_path = "{dir}/t.db"
[server]
mode = "private"
"#,
        dir = directory.display(),
        issuer_key = hex::encode(SigningKey::from_bytes(&[73; 32]).verifying_key().to_bytes())
    );
    let cfg: vnox_gateway::domain::config::Config = toml::from_str(&config)?;
    let mut task = tokio::spawn(async move {
        if let Err(error) = vnox_gateway::run(Arc::new(cfg), None).await {
            eprintln!("gateway run failed: {error:?}");
        }
    });
    for _ in 0..200 {
        if task.is_finished() {
            let outcome = (&mut task).await;
            anyhow::bail!("gateway stopped before listening: {outcome:?}");
        }
        if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            return Ok(Server {
                task,
                port,
                directory,
            });
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    task.abort();
    let _ = std::fs::remove_dir_all(&directory);
    anyhow::bail!("gateway did not start");
}

/// Accepts every certificate (the tests pin the fingerprint themselves) but still checks
/// the TLS 1.3 handshake signature.
#[derive(Debug)]
struct AcceptAll {
    leaf: Mutex<Option<Vec<u8>>>,
}
impl ServerCertVerifier for AcceptAll {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *self
            .leaf
            .lock()
            .map_err(|error| rustls::Error::General(error.to_string()))? =
            Some(end_entity.to_vec());
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        #[allow(deprecated, reason = "test signatures use the configured ring backend")]
        let provider = rustls::crypto::ring::default_provider();
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &provider.signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        #[allow(deprecated, reason = "test signatures use the configured ring backend")]
        let provider = rustls::crypto::ring::default_provider();
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &provider.signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        #[allow(deprecated, reason = "test signatures use the configured ring backend")]
        let provider = rustls::crypto::ring::default_provider();
        provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn client_config(
    versions: &[&'static rustls::SupportedProtocolVersion],
    alpn: bool,
) -> anyhow::Result<(rustls::ClientConfig, Arc<AcceptAll>)> {
    let verifier = Arc::new(AcceptAll {
        leaf: Mutex::new(None),
    });
    #[allow(deprecated, reason = "test transport uses the configured ring backend")]
    let mut config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(versions)?
    .dangerous()
    .with_custom_certificate_verifier(verifier.clone())
    .with_no_client_auth();
    if alpn {
        config.alpn_protocols = vec![ALPN.to_vec()];
    }
    Ok((config, verifier))
}

async fn connect_tls(
    server: &Server,
    config: rustls::ClientConfig,
) -> std::io::Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let tcp = TcpStream::connect(("127.0.0.1", server.port)).await?;
    tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(
            ServerName::IpAddress(std::net::Ipv4Addr::LOCALHOST.into()),
            tcp,
        )
        .await
}

fn unsupported(error: &v5::Error, expected: &str) -> anyhow::Result<()> {
    assert_eq!(
        v5::codes::error_code_or_internal(error.code),
        v5::ErrorCode::UnsupportedVersion
    );
    assert_eq!(error.protocol_min, PROTOCOL_MIN);
    assert_eq!(error.protocol_max, PROTOCOL_MAX);
    assert!(error.message.contains(expected));
    Ok(())
}

#[tokio::test]
async fn tls13_with_alpn_works_and_certificate_fingerprint_matches_the_published_one()
-> anyhow::Result<()> {
    let server = start().await?;
    let (config, verifier) = client_config(&[&rustls::version::TLS13], true)?;
    let tls = connect_tls(&server, config).await?;
    assert_eq!(
        tls.get_ref().1.protocol_version(),
        Some(rustls::ProtocolVersion::TLSv1_3)
    );
    assert_eq!(tls.get_ref().1.alpn_protocol(), Some(ALPN));
    let leaf = verifier.leaf.lock().unwrap().clone().unwrap();
    let seen = hex::encode(spki_fingerprint(&leaf).unwrap());
    let published =
        std::fs::read_to_string(server.directory.join("tls").join("fingerprint.txt")).unwrap();
    assert_eq!(seen, published.trim());
    Ok(())
}

#[tokio::test]
async fn tls12_only_client_is_rejected() -> anyhow::Result<()> {
    let server = start().await?;
    let (config, _) = client_config(&[&rustls::version::TLS12], true)?;
    let result = connect_tls(&server, config).await;
    assert!(result.is_err(), "the listener must not negotiate TLS 1.2");
    Ok(())
}

#[tokio::test]
async fn client_without_alpn_is_rejected_before_any_lnex_byte() -> anyhow::Result<()> {
    let server = start().await?;
    let (config, _) = client_config(&[&rustls::version::TLS13], false)?;
    match connect_tls(&server, config).await {
        Err(_) => {}
        Ok(mut tls) => {
            let mut byte = [0u8; 1];
            let read = tokio::time::timeout(Duration::from_secs(3), tls.read(&mut byte)).await;
            assert!(
                !matches!(read, Ok(Ok(n)) if n > 0),
                "no LNEx data may be sent without ALPN vnox-lnex/5"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn plaintext_garbage_gets_explicit_version_error() -> anyhow::Result<()> {
    let server = start().await?;
    let mut tcp = TcpStream::connect(("127.0.0.1", server.port)).await?;
    tcp.write_all(b"old client without tls").await?;
    let frame: ServerFrame =
        tokio::time::timeout(Duration::from_secs(5), io::read_server_frame(&mut tcp)).await??;
    assert_eq!(frame.request_id, 0);
    let Some(server_frame::Body::Error(error)) = frame.body else {
        anyhow::bail!("expected Error");
    };
    unsupported(&error, "TLS 1.3")?;
    let mut rest = Vec::new();
    tcp.read_to_end(&mut rest).await.unwrap();
    assert!(rest.is_empty(), "connection is closed after the error");
    Ok(())
}

#[test]
fn protocol_constants_are_v5() {
    assert_eq!(LNEX_VERSION, "v5");
    assert_eq!(PROTOCOL_MIN, 5);
    assert_eq!(PROTOCOL_MAX, 5);
    assert_eq!(ALPN, b"vnox-lnex/5");
}
