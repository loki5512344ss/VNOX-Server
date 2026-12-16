use ed25519_dalek::Signer;
use vnox_gateway::proto::v5::{
    Capability, ClientAuth, ClientFrame, client_frame,
    transcript::{ClientAuthFields, ServerHelloFields, client_transcript, server_transcript},
};

#[tokio::test]
async fn silent_v2_style_client_gets_explicit_version_error() -> anyhow::Result<()> {
    // An LNEx v2 client waits for the server HELLO and sends nothing.
    let server = start().await?;
    let mut tcp = TcpStream::connect(("127.0.0.1", server.port)).await?;
    let frame: ServerFrame =
        tokio::time::timeout(Duration::from_secs(8), io::read_server_frame(&mut tcp)).await??;
    assert_eq!(frame.request_id, 0);
    let Some(server_frame::Body::Error(error)) = frame.body else {
        anyhow::bail!("expected Error");
    };
    unsupported(&error, "LNEx v5")?;
    Ok(())
}

fn account_proof(public_key: &[u8; 32]) -> anyhow::Result<Vec<u8>> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;
    let claims = serde_json::to_vec(&serde_json::json!({
        "version":1,"issuer":"8a1495ae-7174-4d22-94a5-080f61aa1691",
        "subject":"c3ebd30f-6bb4-4c31-9016-bec57e986c93","public_key":hex::encode(public_key),
        "issued_at":now,"expires_at":now+600,"audience":"vnox-gateway"
    }))?;
    let mut signed = b"VNOX-CENTRAL-ACCOUNT-v1\0".to_vec();
    signed.extend_from_slice(&claims);
    Ok(serde_json::to_vec(
        &serde_json::json!({"claims":hex::encode(claims),"signature":hex::encode(SigningKey::from_bytes(&[73;32]).sign(&signed).to_bytes())}),
    )?)
}

async fn authenticate(
    tls: &mut tokio_rustls::client::TlsStream<TcpStream>,
    signing_binding: Option<[u8; 32]>,
    include_account: bool,
) -> anyhow::Result<ServerFrame> {
    let binding: [u8; 32] = tls
        .get_ref()
        .1
        .export_keying_material([0u8; 32], EXPORTER_LABEL, None)?;
    let frame = io::read_server_frame(tls).await?;
    assert_eq!(frame.request_id, 0);
    let Some(server_frame::Body::ServerHello(hello)) = frame.body else {
        anyhow::bail!("expected ServerHello");
    };
    assert_eq!((hello.protocol_min, hello.protocol_max), (5, 5));
    let caps: Vec<Capability> = hello
        .capabilities
        .iter()
        .map(|c| Capability::try_from(*c).map_err(|_| anyhow::anyhow!("unknown capability")))
        .collect::<anyhow::Result<_>>()?;
    // The server ServerHello is signed over this connection's exporter.
    let signature = ed25519_dalek::Signature::from_slice(&hello.signature)?;
    let public_key: [u8; 32] = hello
        .server_pubkey
        .as_slice()
        .try_into()
        .map_err(|_| anyhow::anyhow!("server public key has an invalid length"))?;
    let verifying = ed25519_dalek::VerifyingKey::from_bytes(&public_key)?;
    let fields = ServerHelloFields {
        protocol_min: hello.protocol_min,
        protocol_max: hello.protocol_max,
        capabilities: &caps,
        node_name: &hello.node_name,
        private_mode: hello.private_mode,
        server_pubkey: &hello.server_pubkey,
        challenge: &hello.challenge,
    };
    verifying.verify_strict(&server_transcript(&binding, &fields), &signature)?;
    let key = SigningKey::generate(&mut rand::rng());
    let pubkey = key.verifying_key().to_bytes();
    let proof = if include_account {
        account_proof(&pubkey)?
    } else {
        Vec::new()
    };
    let auth_fields = ClientAuthFields {
        protocol_version: PROTOCOL_MIN,
        capabilities: &caps,
        client_pubkey: &pubkey,
        nickname: "tls-test",
        account_proof: &proof,
    };
    let signed_with = signing_binding.unwrap_or(binding);
    let transcript = client_transcript(
        &signed_with,
        &hello.server_pubkey,
        &hello.challenge,
        &hello.signature,
        &auth_fields,
    );
    let auth = ClientAuth {
        protocol_version: PROTOCOL_MIN,
        capabilities: caps.iter().map(|c| *c as i32).collect(),
        client_pubkey: pubkey.to_vec(),
        nickname: "tls-test".into(),
        account_proof: proof,
        signature: key.sign(&transcript).to_bytes().to_vec(),
    };
    io::send_client_frame(
        tls,
        &ClientFrame {
            request_id: 1,
            body: Some(client_frame::Body::ClientAuth(auth)),
        },
    )
    .await?;
    io::read_server_frame(tls).await
}

fn error_of(frame: ServerFrame) -> anyhow::Result<v5::Error> {
    match frame.body {
        Some(server_frame::Body::Error(error)) => Ok(error),
        other => anyhow::bail!("expected Error, got {other:?}"),
    }
}

#[tokio::test]
async fn full_handshake_over_tls_creates_a_session() -> anyhow::Result<()> {
    let server = start().await?;
    let (config, _) = client_config(&[&rustls::version::TLS13], true)?;
    let mut tls = connect_tls(&server, config).await?;
    let frame = authenticate(&mut tls, None, true).await?;
    assert_eq!(frame.request_id, 1);
    let Some(server_frame::Body::Session(session)) = frame.body else {
        anyhow::bail!("expected Session");
    };
    for cap in [
        Capability::LiveProfiles,
        Capability::NodeSettings,
        Capability::ChannelStructure,
        Capability::Forums,
        Capability::DeviceDelivery,
    ] {
        assert!(session.capabilities.contains(&(cap as i32)));
    }
    Ok(())
}

#[tokio::test]
async fn auth_signed_for_another_tls_connection_is_rejected() -> anyhow::Result<()> {
    let server = start().await?;
    let (config, _) = client_config(&[&rustls::version::TLS13], true)?;
    let mut tls = connect_tls(&server, config).await?;
    let frame = authenticate(&mut tls, Some([0x42; 32]), true).await?;
    assert_eq!(frame.request_id, 1);
    let error = error_of(frame)?;
    assert_eq!(
        v5::codes::error_code_or_internal(error.code),
        v5::ErrorCode::AuthFailed
    );
    Ok(())
}

#[tokio::test]
async fn valid_device_signature_without_a_central_account_is_rejected() -> anyhow::Result<()> {
    let server = start().await?;
    let (config, _) = client_config(&[&rustls::version::TLS13], true)?;
    let mut tls = connect_tls(&server, config).await?;
    let frame = authenticate(&mut tls, None, false).await?;
    assert_eq!(frame.request_id, 1);
    let error = error_of(frame)?;
    assert_eq!(
        v5::codes::error_code_or_internal(error.code),
        v5::ErrorCode::AuthFailed
    );
    assert!(error.message.contains("Central account"));
    Ok(())
}

#[tokio::test]
async fn old_alpn_is_rejected_before_any_lnex_byte() -> anyhow::Result<()> {
    let server = start().await?;
    for alpn in [b"vnox-lnex/4".as_slice(), b"vnox-lnex/3".as_slice()] {
        let (mut config, _) = client_config(&[&rustls::version::TLS13], true)?;
        config.alpn_protocols = vec![alpn.to_vec()];
        assert!(connect_tls(&server, config).await.is_err());
    }
    Ok(())
}
