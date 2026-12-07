#[tokio::test]
async fn silent_v2_style_client_gets_explicit_version_error() -> anyhow::Result<()> {
    // An LNEx v2 client waits for the server HELLO and sends nothing.
    let server = start().await?;
    let mut tcp = TcpStream::connect(("127.0.0.1", server.port)).await?;
    let (id, _, payload) =
        tokio::time::timeout(Duration::from_secs(8), read_frame(&mut tcp)).await??;
    assert_eq!(id, PacketId::Error as u16);
    let error = ErrorPayload::decode(payload.as_slice()).unwrap();
    assert_eq!(error.code, ErrorCode::VersionMismatch as u32);
    assert!(error.message.contains("LNEx v4"));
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
) -> anyhow::Result<(u16, Vec<u8>)> {
    let binding = tls
        .get_ref()
        .1
        .export_keying_material([0u8; 32], EXPORTER_LABEL, None)?;
    let (id, sequence, payload) = read_frame(tls).await?;
    assert_eq!((id, sequence), (PacketId::Hello as u16, 0));
    let mut hello = HelloPayload::decode(payload.as_slice())?;
    assert_eq!(hello.lnex_version, LNEX_VERSION);
    // The server HELLO is signed over this connection's exporter.
    let signature = ed25519_dalek::Signature::from_slice(&hello.server_signature)?;
    let public_key: [u8; 32] = hello
        .server_pubkey
        .as_slice()
        .try_into()
        .map_err(|_| anyhow::anyhow!("server public key has an invalid length"))?;
    let verifying = ed25519_dalek::VerifyingKey::from_bytes(&public_key)?;
    hello.server_signature.clear();
    verifying.verify_strict(
        &server_hello_transcript(&binding, &hello.encode_to_vec()),
        &signature,
    )?;
    let key = SigningKey::generate(&mut rand::rng());
    let mut auth = AuthPayload {
        client_pubkey: key.verifying_key().to_bytes().to_vec(),
        nickname: "tls-test".into(),
        lnex_version: LNEX_VERSION.into(),
        signature: Vec::new(),
        account_proof: if include_account {
            account_proof(&key.verifying_key().to_bytes())?
        } else {
            Vec::new()
        },
    };
    let signed_with = signing_binding.unwrap_or(binding);
    let transcript = client_auth_transcript(&signed_with, &payload, &auth.encode_to_vec());
    auth.signature = key.sign(&transcript).to_bytes().to_vec();
    tls.write_all(&frame(PacketId::Auth, 0, &auth.encode_to_vec()))
        .await?;
    let (id, _, payload) = read_frame(tls).await?;
    Ok((id, payload))
}

#[tokio::test]
async fn full_handshake_over_tls_creates_a_session() -> anyhow::Result<()> {
    let server = start().await?;
    let (config, _) = client_config(&[&rustls::version::TLS13], true)?;
    let mut tls = connect_tls(&server, config).await?;
    let (id, _) = authenticate(&mut tls, None, true).await?;
    assert_eq!(id, PacketId::Session as u16);
    Ok(())
}

#[tokio::test]
async fn auth_signed_for_another_tls_connection_is_rejected() -> anyhow::Result<()> {
    let server = start().await?;
    let (config, _) = client_config(&[&rustls::version::TLS13], true)?;
    let mut tls = connect_tls(&server, config).await?;
    let (id, payload) = authenticate(&mut tls, Some([0x42; 32]), true).await?;
    assert_eq!(id, PacketId::Error as u16);
    let error = ErrorPayload::decode(payload.as_slice()).unwrap();
    assert_eq!(error.code, ErrorCode::AuthFailed as u32);
    Ok(())
}

#[tokio::test]
async fn valid_device_signature_without_a_central_account_is_rejected() -> anyhow::Result<()> {
    let server = start().await?;
    let (config, _) = client_config(&[&rustls::version::TLS13], true)?;
    let mut tls = connect_tls(&server, config).await?;
    let (id, payload) = authenticate(&mut tls, None, false).await?;
    assert_eq!(id, PacketId::Error as u16);
    let error = ErrorPayload::decode(payload.as_slice()).unwrap();
    assert_eq!(error.code, ErrorCode::AuthFailed as u32);
    assert!(error.message.contains("Central account"));
    Ok(())
}

#[tokio::test]
async fn old_v3_alpn_is_rejected_before_any_lnex_byte() -> anyhow::Result<()> {
    let server = start().await?;
    let (mut config, _) = client_config(&[&rustls::version::TLS13], true)?;
    config.alpn_protocols = vec![b"vnox-lnex/3".to_vec()];
    assert!(connect_tls(&server, config).await.is_err());
    Ok(())
}
