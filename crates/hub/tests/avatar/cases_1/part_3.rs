#[tokio::test]
async fn oversized_bodies_are_refused() -> anyhow::Result<()> {
    let fx = fixture().await?;
    let alice = fx.email_user("alice@example.com").await?;
    let mut big = png(64, 64)?;
    big.resize(2 * 1024 * 1024 + 1, 0);
    // Without a Content-Length (chunked), the read itself stops at the limit.
    assert_error(
        fx.upload(&alice, "image/png", big.clone()).await?,
        StatusCode::PAYLOAD_TOO_LARGE,
        "too_large",
    )
    .await?;
    // With an announced length, it is refused before reading.
    let response = fx
        .send(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/account/avatar")
                .header("cookie", format!("__Host-vnox_session={}", alice.token))
                .header("x-csrf-token", &alice.csrf)
                .header("origin", ORIGIN)
                .header("content-type", "image/png")
                .header("content-length", big.len())
                .body(Body::from(big))
                .unwrap(),
        )
        .await?;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    // Unauthenticated callers never get their body read or decoded.
    let response = fx
        .change(
            Method::POST,
            None,
            None,
            Some(ORIGIN),
            "image/png",
            vec![0; 3 << 20],
        )
        .await?;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(fx.avatar_rows().await?, 0);
    Ok(())
}

#[tokio::test]
async fn decompression_bomb_and_odd_dimensions_are_refused_before_decoding() -> anyhow::Result<()> {
    let fx = fixture().await?;
    let alice = fx.email_user("alice@example.com").await?;

    // Tiny files whose headers claim huge or oversized pictures.
    for (w, h) in [(60_000, 60_000), (4097, 64), (64, 4097), (u32::MAX >> 1, 1)] {
        let lie = claim_size(&png(64, 64)?, w, h);
        assert!(lie.len() < 100_000);
        assert_error(
            fx.upload(&alice, "image/png", lie).await?,
            StatusCode::UNPROCESSABLE_ENTITY,
            "bad_dimensions",
        )
        .await?;
    }
    // Real, merely oversized or undersized pictures.
    assert_error(
        fx.upload(&alice, "image/png", png(4097, 40)?).await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "bad_dimensions",
    )
    .await?;
    assert_error(
        fx.upload(&alice, "image/jpeg", jpeg(16, 16)?).await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "bad_dimensions",
    )
    .await?;
    // Truncated and corrupted data.
    let mut cut = png(300, 300)?;
    cut.truncate(cut.len() / 2);
    assert_error(
        fx.upload(&alice, "image/png", cut).await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_image",
    )
    .await?;
    let mut cut = jpeg(300, 300)?;
    cut.truncate(60);
    let response = fx.upload(&alice, "image/jpeg", cut).await?;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(fx.avatar_rows().await?, 0);
    Ok(())
}

#[tokio::test]
async fn a_new_upload_replaces_the_old_one() -> anyhow::Result<()> {
    let fx = fixture().await?;
    let alice = fx.email_user("alice@example.com").await?;
    let first = json(fx.upload(&alice, "image/png", png(100, 100)?).await?).await?["avatar_url"]
        .as_str()
        .unwrap()
        .to_owned();
    let second = json(fx.upload(&alice, "image/jpeg", jpeg(150, 150)?).await?).await?["avatar_url"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(first, second);
    assert_eq!(fx.avatar_rows().await?, 1);
    assert_eq!(fx.get(&first).await?.status(), StatusCode::NOT_FOUND);
    assert_eq!(fx.get(&second).await?.status(), StatusCode::OK);
    assert_eq!(fx.session_avatar(&alice).await?, second);
    Ok(())
}

#[tokio::test]
async fn delete_restores_vnox_default_and_legacy_provider_images_are_never_exposed()
-> anyhow::Result<()> {
    let fx = fixture().await?;
    let github = fx.github_user().await?;
    let default = vnox_hub::avatar::default_url(&github.user.user_id);
    assert_eq!(fx.session_avatar(&github).await?, default);

    let url = json(fx.upload(&github, "image/png", png(64, 64)?).await?).await?["avatar_url"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(fx.session_avatar(&github).await?, url);

    let response = fx.remove(&github).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(json(response).await?["avatar_url"], default);
    assert_eq!(fx.session_avatar(&github).await?, default);
    assert_eq!(fx.get(&url).await?.status(), StatusCode::NOT_FOUND);
    assert_eq!(fx.avatar_rows().await?, 0);

    // Removing again is harmless; email accounts also get a stable VNOX default.
    assert_eq!(fx.remove(&github).await?.status(), StatusCode::OK);
    let alice = fx.email_user("alice@example.com").await?;
    fx.upload(&alice, "image/png", png(64, 64)?).await?;
    let response = fx.remove(&alice).await?;
    let alice_default = vnox_hub::avatar::default_url(&alice.user.user_id);
    assert_eq!(json(response).await?["avatar_url"], alice_default);
    assert_eq!(fx.session_avatar(&alice).await?, alice_default);
    // Simulate an old row that still carries a GitHub provider URL.
    sqlx::query("UPDATE accounts SET avatar_url=? WHERE user_id=?")
        .bind(GITHUB_AVATAR)
        .bind(&github.user.user_id)
        .execute(&fx.state.database)
        .await
        .unwrap();
    assert_eq!(fx.session_avatar(&github).await?, default);
    Ok(())
}

#[tokio::test]
async fn avatar_urls_are_validated_and_unknown_ids_are_not_found() -> anyhow::Result<()> {
    let fx = fixture().await?;
    for path in [
        "/v1/avatars/".to_owned(),
        "/v1/avatars/abc".to_owned(),
        format!("/v1/avatars/{}", "0".repeat(64)),
        format!("/v1/avatars/{}", "G".repeat(64)),
        format!("/v1/avatars/{}", "A".repeat(64)),
        "/v1/avatars/..%2F..%2Fhub.sqlite3".to_owned(),
    ] {
        let response = fx.get(&path).await?;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        assert_eq!(response.headers()["cache-control"], "no-store");
    }
    Ok(())
}

#[tokio::test]
async fn upload_rate_limit_applies_per_account() -> anyhow::Result<()> {
    let fx = fixture().await?;
    let alice = fx.email_user("alice@example.com").await?;
    let bob = fx.email_user("bob@example.com").await?;
    let image = png(64, 64)?;
    for _ in 0..10 {
        assert_eq!(
            fx.upload(&alice, "image/png", image.clone())
                .await?
                .status(),
            StatusCode::OK
        );
    }
    assert_error(
        fx.upload(&alice, "image/png", image.clone()).await?,
        StatusCode::TOO_MANY_REQUESTS,
        "try_later",
    )
    .await?;
    assert_error(
        fx.remove(&alice).await?,
        StatusCode::TOO_MANY_REQUESTS,
        "try_later",
    )
    .await?;
    // Another account from the same source still has its own budget.
    assert_eq!(
        fx.upload(&bob, "image/png", image).await?.status(),
        StatusCode::OK
    );
    Ok(())
}

#[tokio::test]
async fn upload_rate_limit_applies_per_source() -> anyhow::Result<()> {
    let fx = fixture().await?;
    let image = png(64, 64)?;
    let mut accepted = 0;
    for n in 0..40 {
        let user = fx.email_user(&format!("user{n}@example.com")).await?;
        let response = fx
            .send(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/account/avatar")
                    .header("cookie", format!("__Host-vnox_session={}", user.token))
                    .header("x-csrf-token", &user.csrf)
                    .header("origin", ORIGIN)
                    .header("x-forwarded-for", "203.0.113.9")
                    .header("content-type", "image/png")
                    .body(Body::from(image.clone()))
                    .unwrap(),
            )
            .await?;
        match response.status() {
            StatusCode::OK => accepted += 1,
            StatusCode::TOO_MANY_REQUESTS => break,
            other => panic!("unexpected {other}"),
        }
    }
    assert_eq!(accepted, 30);
    Ok(())
}

#[tokio::test]
async fn deleting_an_account_removes_its_avatar() -> anyhow::Result<()> {
    let fx = fixture().await?;
    let alice = fx.email_user("alice@example.com").await?;
    fx.upload(&alice, "image/png", png(64, 64)?).await?;
    sqlx::query("DELETE FROM accounts WHERE user_id=?")
        .bind(&alice.user.user_id)
        .execute(&fx.state.database)
        .await
        .unwrap();
    assert_eq!(fx.avatar_rows().await?, 0);
    Ok(())
}
