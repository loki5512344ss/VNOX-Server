#[tokio::test]
async fn generated_defaults_are_stable_pngs_without_account_enumeration() -> anyhow::Result<()> {
    let fx = fixture().await?;
    let id = uuid::Uuid::new_v4().to_string();
    let url = vnox_hub::avatar::default_url(&id);
    let response = fx.get(&url).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "image/png");
    assert_eq!(
        response.headers()["cache-control"],
        "public, max-age=31536000, immutable"
    );
    let first = to_bytes(response.into_body(), usize::MAX).await?;
    assert_eq!(image::load_from_memory(&first).unwrap().width(), 256);
    assert_eq!(
        first,
        to_bytes(fx.get(&url).await?.into_body(), usize::MAX)
            .await
            .unwrap()
    );
    let other = vnox_hub::avatar::default_url(&uuid::Uuid::new_v4().to_string());
    assert_ne!(
        first,
        to_bytes(fx.get(&other).await?.into_body(), usize::MAX)
            .await
            .unwrap()
    );
    assert_eq!(
        fx.get("/v1/avatars/default/not-a-uuid").await?.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(fx.avatar_rows().await?, 0);
    Ok(())
}
