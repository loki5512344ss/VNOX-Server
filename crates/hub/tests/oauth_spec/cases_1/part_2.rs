#[tokio::test]
async fn given_stalled_token_body_when_identifying_then_request_deadline_applies()
-> anyhow::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = Url::parse(&format!("http://{}/", listener.local_addr()?))?;
    let (sender, requests) = mpsc::unbounded_channel();
    let task = tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        let mut bytes = [0; 4096];
        if stream.read(&mut bytes).await.is_err() {
            return;
        }
        let _ = sender.send("token request received".to_owned());
        if stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n{").await.is_err() { return; }
        tokio::time::sleep(Duration::from_secs(30)).await;
    });
    let mut fixture = Fixture {
        base,
        requests,
        task,
    };
    let provider = fixture.provider()?;
    let result =
        tokio::time::timeout(Duration::from_secs(18), provider.identify("code", VERIFIER)).await?;
    assert!(result.is_err(), "stalled token body was accepted");
    fixture.request().await?;
    Ok(())
}

#[tokio::test]
async fn given_exact_size_limits_when_identifying_then_boundary_values_are_accepted()
-> anyhow::Result<()> {
    let token = "A".repeat(8192);
    let mut token_body =
        serde_json::json!({"access_token": token, "token_type": "Bearer"}).to_string();
    token_body.push_str(&" ".repeat(32768 - token_body.len()));
    let mut profile_body = PROFILE.to_owned();
    profile_body.push_str(&" ".repeat(65536 - profile_body.len()));
    let mut fixture = Fixture::start(vec![
        response("200 OK", &token_body),
        response("200 OK", &profile_body),
    ])
    .await?;
    assert_eq!(
        fixture
            .provider()?
            .identify(&"c".repeat(1024), &format!("{}._~-", "a".repeat(124)))
            .await?
            .id,
        42
    );
    fixture.request().await?;
    let request = fixture.request().await?;
    assert_eq!(
        header(&request, "authorization"),
        Some(format!("Bearer {token}").as_str())
    );
    Ok(())
}

#[tokio::test]
async fn given_invalid_bearer_grammar_when_identifying_then_no_profile() -> anyhow::Result<()> {
    for token in [
        " leading",
        "trailing ",
        "inner space",
        "a\tb",
        "a\nb",
        "a\rb",
        "a\u{7f}b",
        "a\u{1}b",
        "a=b",
        "=abc",
        "a=b=",
        "é",
        "a:b",
    ] {
        let body = serde_json::json!({"access_token": token, "token_type": "Bearer"}).to_string();
        let mut fixture =
            Fixture::start(vec![response("200 OK", &body), response("200 OK", PROFILE)]).await?;
        assert!(
            fixture
                .provider()?
                .identify("code", VERIFIER)
                .await
                .is_err(),
            "accepted invalid bearer {token:?}"
        );
        fixture.request().await?;
        assert!(
            fixture.requests.try_recv().is_err(),
            "profile fetched after invalid bearer"
        );
    }
    Ok(())
}

#[tokio::test]
async fn given_valid_bearer_grammar_when_identifying_then_header_preserves_token()
-> anyhow::Result<()> {
    for token in ["AZaz09-._~+/", "AZaz09-._~+/=", "AZaz09-._~+/=="] {
        let body = serde_json::json!({"access_token": token, "token_type": "Bearer"}).to_string();
        let mut fixture =
            Fixture::start(vec![response("200 OK", &body), response("200 OK", PROFILE)]).await?;
        assert_eq!(fixture.provider()?.identify("code", VERIFIER).await?.id, 42);
        fixture.request().await?;
        let request = fixture.request().await?;
        assert_eq!(
            header(&request, "authorization"),
            Some(format!("Bearer {token}").as_str())
        );
    }
    Ok(())
}

struct Fixture {
    base: Url,
    requests: mpsc::UnboundedReceiver<String>,
    task: JoinHandle<()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Fixture {
    async fn start(responses: Vec<String>) -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let base = Url::parse(&format!("http://{}/", listener.local_addr()?))?;
        let (sender, requests) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let Ok(count) = stream.read(&mut buffer).await else {
                        return;
                    };
                    if count == 0 {
                        return;
                    }
                    request.extend_from_slice(&buffer[..count]);
                    if request.len() > 32768 {
                        return;
                    }
                    let text = String::from_utf8_lossy(&request);
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .lines()
                            .find_map(|line| {
                                let (key, value) = line.split_once(':')?;
                                key.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break;
                        }
                    }
                }
                if sender
                    .send(String::from_utf8_lossy(&request).into_owned())
                    .is_err()
                {
                    return;
                }
                if stream.write_all(response.as_bytes()).await.is_err() {
                    return;
                }
            }
        });
        Ok(Self {
            base,
            requests,
            task,
        })
    }

    fn provider(&self) -> anyhow::Result<GitHubProvider> {
        #[allow(
            deprecated,
            reason = "test transport uses the configured ring TLS backend"
        )]
        let _ = rustls::crypto::ring::default_provider().install_default();
        GitHubProvider::with_transport(
            &GitHubConfig {
                client_id: "client +&=%".into(),
                client_secret: "secret +&=%".into(),
            },
            &Url::parse("https://hub.example/some/path?ignored=yes")?,
            reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            self.base.join("authorize?existing=kept")?,
            self.base.join("token")?,
            self.base.join("profile")?,
        )
    }

    async fn request(&mut self) -> anyhow::Result<String> {
        tokio::time::timeout(Duration::from_secs(2), self.requests.recv())
            .await?
            .ok_or_else(|| anyhow::anyhow!("fixture received no request"))
    }
}

fn response(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn header<'a>(request: &'a str, name: &str) -> Option<&'a str> {
    request.split("\r\n\r\n").next()?.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

#[test]
fn given_appendix_b_verifier_when_hashed_then_exact_s256_challenge() {
    assert_eq!(pkce_challenge(VERIFIER), CHALLENGE);
}

#[test]
fn given_new_authorizations_when_generating_pkce_then_url_safe_unique_pairs() {
    let mut verifiers = HashSet::new();
    let mut challenges = HashSet::new();
    for _ in 0..64 {
        let (challenge, verifier) = new_pkce();
        for value in [&challenge, &verifier] {
            assert_eq!(value.len(), 43);
            assert!(
                value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            );
        }
        assert!(verifiers.insert(verifier));
        assert!(challenges.insert(challenge));
    }
}
