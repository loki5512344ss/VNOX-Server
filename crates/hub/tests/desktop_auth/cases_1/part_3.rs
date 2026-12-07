#[tokio::test]
async fn desktop_avatar_requires_live_secret_device_signature_and_bounded_valid_png()
-> anyhow::Result<()> {
    let (_dir, state, app, session, csrf) = setup().await?;
    let (key, secret, _) = enroll(&app, &session, &csrf).await?;
    let other = ed25519_dalek::SigningKey::generate(&mut rand::rng());
    for (signer, secret, time) in [
        (&other, secret.as_str(), store::now()),
        (
            &key,
            "0000000000000000000000000000000000000000000000000000000000000000",
            store::now(),
        ),
        (&key, secret.as_str(), store::now() - 61),
    ] {
        assert_eq!(
            mutate(
                &app,
                "POST",
                "/v1/auth/desktop/avatar",
                signer,
                secret,
                test_png()?,
                time
            )
            .await?
            .0,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        mutate(
            &app,
            "POST",
            "/v1/auth/desktop/avatar",
            &key,
            &secret,
            b"not png".to_vec(),
            store::now()
        )
        .await?
        .0,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    assert_eq!(
        mutate(
            &app,
            "POST",
            "/v1/auth/desktop/avatar",
            &key,
            &secret,
            vec![0; 2 * 1024 * 1024 + 1],
            store::now()
        )
        .await?
        .0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    sqlx::query("UPDATE desktop_devices SET expires_at=0")
        .execute(&state.database)
        .await
        .unwrap();
    assert_eq!(
        mutate(
            &app,
            "DELETE",
            "/v1/auth/desktop/avatar",
            &key,
            &secret,
            Vec::new(),
            store::now()
        )
        .await?
        .0,
        StatusCode::UNAUTHORIZED
    );
    sqlx::query("DELETE FROM desktop_devices")
        .execute(&state.database)
        .await
        .unwrap();
    assert_eq!(
        mutate(
            &app,
            "POST",
            "/v1/auth/desktop/profile",
            &key,
            &secret,
            br#"{"display_name":"Changed"}"#.to_vec(),
            store::now()
        )
        .await?
        .0,
        StatusCode::UNAUTHORIZED
    );
    Ok(())
}
