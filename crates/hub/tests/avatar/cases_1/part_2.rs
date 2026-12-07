#[tokio::test]
async fn upload_reencodes_to_a_square_png_and_serves_it_with_safe_headers() -> anyhow::Result<()> {
    let fx = fixture().await?;
    let alice = fx.email_user("alice@example.com").await?;
    assert_eq!(
        fx.session_avatar(&alice).await?,
        vnox_hub::avatar::default_url(&alice.user.user_id)
    );

    let response = fx.upload(&alice, "image/png", png(600, 300)?).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let url = json(response).await?["avatar_url"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(url.starts_with("/v1/avatars/"));
    assert_eq!(url.len(), "/v1/avatars/".len() + 64);
    assert_eq!(fx.session_avatar(&alice).await?, url);

    let served = fx.get(&url).await?;
    assert_eq!(served.status(), StatusCode::OK);
    let h = served.headers();
    assert_eq!(h["content-type"], "image/png");
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert_eq!(h["cache-control"], "public, max-age=31536000, immutable");
    assert!(
        h["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("default-src 'none'")
    );
    assert!(h.get("set-cookie").is_none());
    let body = bytes(served).await?;
    let decoded = image::load_from_memory(&body).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (256, 256));
    // The id is the content hash.
    assert_eq!(
        url,
        format!("/v1/avatars/{}", vnox_hub::avatar::content_id(&body))
    );
    Ok(())
}

#[tokio::test]
async fn jpeg_and_webp_are_accepted_and_exif_and_png_text_chunks_are_removed() -> anyhow::Result<()>
{
    let fx = fixture().await?;
    let alice = fx.email_user("alice@example.com").await?;

    let tagged = with_exif(&jpeg(200, 200)?, "SECRET-GPS-48.8566N");
    assert!(contains(&tagged, b"SECRET-GPS"));
    let response = fx.upload(&alice, "image/jpeg", tagged).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let url = json(response).await?["avatar_url"]
        .as_str()
        .unwrap()
        .to_owned();
    let body = to_bytes(fx.get(&url).await?.into_body(), usize::MAX)
        .await
        .unwrap();
    assert!(!contains(&body, b"SECRET"));
    assert!(!contains(&body, b"Exif"));
    assert_eq!(chunk_names(&body)?, ["IHDR", "IDAT", "IEND"]);

    let marked = with_chunk(&png(100, 100)?, b"tEXt", b"Comment\0SECRET-AUTHOR");
    let marked = with_chunk(&marked, b"eXIf", b"SECRET-EXIF");
    assert!(contains(&marked, b"SECRET-AUTHOR"));
    let response = fx.upload(&alice, "image/png", marked).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let url = json(response).await?["avatar_url"]
        .as_str()
        .unwrap()
        .to_owned();
    let body = to_bytes(fx.get(&url).await?.into_body(), usize::MAX)
        .await
        .unwrap();
    assert!(!contains(&body, b"SECRET"));
    assert_eq!(chunk_names(&body)?, ["IHDR", "IDAT", "IEND"]);

    let response = fx.upload(&alice, "image/webp", webp(120, 90)?).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let url = json(response).await?["avatar_url"]
        .as_str()
        .unwrap()
        .to_owned();
    let served = fx.get(&url).await?;
    assert_eq!(served.headers()["content-type"], "image/png");
    let decoded = image::load_from_memory(&bytes(served).await?).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (256, 256));
    Ok(())
}

#[tokio::test]
async fn changes_need_session_csrf_and_exact_origin() -> anyhow::Result<()> {
    let fx = fixture().await?;
    let alice = fx.email_user("alice@example.com").await?;
    let image = png(64, 64)?;

    for method in [Method::POST, Method::DELETE] {
        let go = |session, csrf: Option<&str>, origin: Option<&str>| {
            fx.change(
                method.clone(),
                session,
                csrf,
                origin,
                "image/png",
                image.clone(),
            )
        };
        assert_error(
            go(None, Some(&alice.csrf), Some(ORIGIN)).await?,
            StatusCode::UNAUTHORIZED,
            "not_authenticated",
        )
        .await?;
        assert_error(
            go(Some(&alice), None, Some(ORIGIN)).await?,
            StatusCode::FORBIDDEN,
            "invalid_csrf",
        )
        .await?;
        assert_error(
            go(Some(&alice), Some("0".repeat(64).as_str()), Some(ORIGIN)).await?,
            StatusCode::FORBIDDEN,
            "invalid_csrf",
        )
        .await?;
        for origin in [
            None,
            Some("https://evil.example"),
            Some("http://central.loki-code.dev"),
            Some("https://central.loki-code.dev:8443"),
            Some("null"),
        ] {
            assert_error(
                go(Some(&alice), Some(&alice.csrf), origin).await?,
                StatusCode::FORBIDDEN,
                "invalid_origin",
            )
            .await?;
        }
    }
    assert_eq!(fx.avatar_rows().await?, 0);
    Ok(())
}

#[tokio::test]
async fn another_account_cannot_change_or_remove_my_avatar() -> anyhow::Result<()> {
    let fx = fixture().await?;
    let alice = fx.email_user("alice@example.com").await?;
    let bob = fx.email_user("bob@example.com").await?;
    let response = fx.upload(&alice, "image/png", png(64, 64)?).await?;
    let alice_url = json(response).await?["avatar_url"]
        .as_str()
        .unwrap()
        .to_owned();

    // Bob's session with Alice's CSRF token, and Alice's cookie with Bob's token.
    let mixed = [
        fx.change(
            Method::DELETE,
            Some(&bob),
            Some(&alice.csrf),
            Some(ORIGIN),
            "x/y",
            vec![],
        )
        .await?,
        fx.change(
            Method::POST,
            Some(&bob),
            Some(&alice.csrf),
            Some(ORIGIN),
            "image/png",
            png(64, 64)?,
        )
        .await?,
        fx.change(
            Method::DELETE,
            Some(&alice),
            Some(&bob.csrf),
            Some(ORIGIN),
            "x/y",
            vec![],
        )
        .await?,
    ];
    for response in mixed {
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    assert_eq!(fx.session_avatar(&alice).await?, alice_url);
    assert_eq!(
        fx.session_avatar(&bob).await?,
        vnox_hub::avatar::default_url(&bob.user.user_id)
    );

    // Bob acting as himself only affects Bob.
    assert_eq!(
        fx.upload(&bob, "image/png", png(80, 80)?).await?.status(),
        StatusCode::OK
    );
    assert_eq!(fx.remove(&bob).await?.status(), StatusCode::OK);
    assert_eq!(fx.session_avatar(&alice).await?, alice_url);
    assert_eq!(fx.get(&alice_url).await?.status(), StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn wrong_types_and_swapped_extensions_are_refused() -> anyhow::Result<()> {
    let fx = fixture().await?;
    let alice = fx.email_user("alice@example.com").await?;
    let gif = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;".to_vec();
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><script>alert(1)</script></svg>"#.to_vec();

    for (declared, body, code) in [
        ("image/gif", gif.clone(), "unsupported_type"),
        ("image/png", gif, "unsupported_type"),
        ("image/svg+xml", svg.clone(), "unsupported_type"),
        ("image/png", svg, "unsupported_type"),
        ("text/plain", b"hello".to_vec(), "unsupported_type"),
        ("application/json", b"{}".to_vec(), "unsupported_type"),
        (
            "image/png",
            b"not an image at all".to_vec(),
            "unsupported_type",
        ),
        // A JPEG sent as a PNG, a PNG sent as a JPEG, WebP sent as PNG: the name does not matter.
        ("image/png", jpeg(64, 64)?, "type_mismatch"),
        ("image/jpeg", png(64, 64)?, "type_mismatch"),
        ("image/png", webp(64, 64)?, "type_mismatch"),
    ] {
        assert_error(
            fx.upload(&alice, declared, body).await?,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            code,
        )
        .await?;
    }
    // No content type at all.
    let response = fx
        .send(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/account/avatar")
                .header("cookie", format!("__Host-vnox_session={}", alice.token))
                .header("x-csrf-token", &alice.csrf)
                .header("origin", ORIGIN)
                .body(Body::from(png(64, 64)?))
                .unwrap(),
        )
        .await?;
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(fx.avatar_rows().await?, 0);
    Ok(())
}
