#[tokio::test]
async fn blocked_login_ip_cannot_spend_other_visitors_global_budget() -> anyhow::Result<()> {
    let (_dir, state) = setup(false).await?;
    for _ in 0..20 {
        assert!(state.auth.allow("192.0.2.1"));
    }
    for _ in 0..400 {
        assert!(!state.auth.allow("192.0.2.1"));
    }
    assert!(state.auth.allow("192.0.2.2"));
    Ok(())
}

#[test]
fn production_provider_uses_fixed_callback_and_s256_without_repository_scopes() {
    let origin = url::Url::parse("https://central.loki-code.dev").unwrap();
    let provider = auth::provider::GitHubProvider::new(
        &auth::GitHubConfig {
            client_id: "public-fixture-id".into(),
            client_secret: "fixture-secret-not-real".into(),
        },
        &origin,
    )
    .unwrap();
    let (challenge, _) = auth::provider::new_pkce();
    let target = provider.authorize("fixture-state", &challenge);
    assert_eq!(target.host_str(), Some("github.com"));
    let pairs = target
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(
        pairs["redirect_uri"],
        "https://central.loki-code.dev/v1/auth/github/callback"
    );
    assert_eq!(pairs["code_challenge_method"], "S256");
    assert!(!pairs["code_challenge"].is_empty());
    assert_eq!(pairs["state"], "fixture-state");
    assert!(!pairs.contains_key("scope"));
    assert!(!target.as_str().contains("fixture-secret-not-real"));
}

#[tokio::test]
async fn persisted_session_is_hashed_and_expiry_is_enforced_without_cleanup() -> anyhow::Result<()>
{
    let (_dir, state) = setup(false).await?;
    let user = store::upsert_identity(
        &state.database,
        &GitHubProfile {
            id: 456,
            login: "fixture".into(),
            name: None,
            avatar_url: None,
        },
    )
    .await
    .unwrap();
    let (raw, _) = store::create_session(&state.database, &user.user_id)
        .await
        .unwrap();
    let persisted: String = sqlx::query_scalar("SELECT token_hash FROM web_sessions")
        .fetch_one(&state.database)
        .await
        .unwrap();
    assert_eq!(persisted, store::hash(&raw));
    assert_ne!(persisted, raw);
    assert!(
        store::get_session(&state.database, &raw)
            .await
            .unwrap()
            .is_some()
    );
    sqlx::query("UPDATE web_sessions SET expires_at=0")
        .execute(&state.database)
        .await
        .unwrap();
    assert!(
        store::get_session(&state.database, &raw)
            .await
            .unwrap()
            .is_none()
    );
    Ok(())
}
