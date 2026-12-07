#[tokio::test]
async fn budgets_limit_accounts_and_sources_independently() -> anyhow::Result<()> {
    let f = fixture().await?;
    let s = f.login("person@example.org").await?;
    for _ in 0..10 {
        assert_eq!(f.update(&s, "person", "Person").await?.0, StatusCode::OK);
    }
    assert_eq!(
        f.update(&s, "person", "Person").await?.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    for i in 0..2 {
        let s = f.login(&format!("p{i}@example.org")).await?;
        for _ in 0..10 {
            assert_eq!(
                f.update(&s, &format!("person{i}"), "Name").await?.0,
                StatusCode::OK
            );
        }
    }
    let s = f.login("last@example.org").await?;
    assert_eq!(
        f.update(&s, "last_person", "Name").await?.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    let mut r = f.request(
        &s,
        json!({"handle":"last_person","display_name":"Name"}).to_string(),
    )?;
    r.headers_mut()
        .insert("x-forwarded-for", "192.0.2.1".parse().unwrap());
    assert_eq!(f.send(Ok(r)).await?.0, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn github_relogin_preserves_selected_profile_and_own_avatar() -> anyhow::Result<()> {
    use vnox_hub::auth::provider::GitHubProfile;
    let f = fixture().await?;
    let mut provider = GitHubProfile {
        id: 123,
        login: "original".into(),
        name: Some("Provider name".into()),
        avatar_url: Some("https://avatars.githubusercontent.com/u/123".into()),
    };
    let user = store::upsert_identity(&f.state.database, &provider)
        .await
        .unwrap();
    let (token, csrf) = store::create_session(&f.state.database, &user.user_id)
        .await
        .unwrap();
    let s = Session { user, token, csrf };
    let png = image::RgbImage::new(256, 256);
    let mut bytes = std::io::Cursor::new(Vec::new());
    png.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let avatar = vnox_hub::avatar::replace(&f.state.database, &s.user.user_id, bytes.get_ref())
        .await
        .unwrap();
    let (status, body) = f.update(&s, "my_handle", "My name").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user"]["avatar_url"], avatar);
    provider.login = "renamed".into();
    provider.name = Some("New provider name".into());
    let user = store::upsert_identity(&f.state.database, &provider)
        .await
        .unwrap();
    assert_eq!(user.user_id, s.user.user_id);
    assert_eq!(user.handle, "my_handle");
    assert_eq!(user.display_name, "My name");
    assert_eq!(user.avatar_url.as_deref(), Some(avatar.as_str()));
    assert!(user.profile_complete);
    Ok(())
}

#[tokio::test]
async fn upgrading_legacy_database_preserves_accounts_bindings_sessions_and_avatars() {
    let dir = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let issuer = Issuer::load_or_create(dir.path()).unwrap();
    let migrations = tempfile::tempdir().unwrap();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for name in [
        "0001_foundation.sql",
        "0002_github_auth.sql",
        "0003_email_auth.sql",
        "0004_email_resend_chain.sql",
        "0005_avatars.sql",
    ] {
        std::fs::copy(source.join(name), migrations.path().join(name)).unwrap();
    }
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(dir.path().join("hub.sqlite3"))
        .create_if_missing(true)
        .foreign_keys(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    sqlx::migrate::Migrator::new(migrations.path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO accounts(user_id,handle,created_at,display_name) VALUES('legacy-id','u_legacy',1,'Legacy')").execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO external_identities(provider,subject,user_id,linked_at) VALUES('email','legacy@example.org','legacy-id',1)").execute(&pool).await.unwrap();
    let (token, csrf) = store::create_session(&pool, "legacy-id").await.unwrap();
    let avatar = vnox_hub::avatar::replace(&pool, "legacy-id", b"stored legacy avatar")
        .await
        .unwrap();
    pool.close().await;
    let upgraded = database::open(dir.path(), &issuer).await.unwrap();
    let (user, stored_csrf) = store::get_session(&upgraded, &token)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored_csrf, csrf);
    assert_eq!(user.user_id, "legacy-id");
    assert_eq!(user.handle, "u_legacy");
    assert_eq!(user.display_name, "Legacy");
    assert!(!user.profile_complete);
    assert_eq!(user.avatar_url.as_deref(), Some(avatar.as_str()));
    assert_eq!(
        store::upsert_email_identity(&upgraded, "legacy@example.org")
            .await
            .unwrap()
            .user_id,
        "legacy-id"
    );
    // The new index also protects writes outside the HTTP handler.
    assert!(
        sqlx::query("INSERT INTO accounts(user_id,handle,created_at) VALUES('other','U_LEGACY',1)")
            .execute(&upgraded)
            .await
            .is_err()
    );
    upgraded.close().await;
    let reopened = database::open(dir.path(), &issuer).await.unwrap();
    assert!(
        store::get_session(&reopened, &token)
            .await
            .unwrap()
            .is_some()
    );
}
