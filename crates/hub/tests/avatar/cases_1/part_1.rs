use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, Response, StatusCode},
};
use image::{ExtendedColorType, ImageEncoder, RgbImage};
use std::sync::Arc;
use tower::ServiceExt;
use vnox_hub::{
    auth::{
        self,
        provider::GitHubProfile,
        store::{self, User},
    },
    database,
    identity::Issuer,
    web::{self, HubState},
};

const ORIGIN: &str = "https://central.loki-code.dev";
const GITHUB_AVATAR: &str = "https://avatars.githubusercontent.com/u/123?v=4";

struct Session {
    user: User,
    token: String,
    csrf: String,
}

struct Fixture {
    _dir: tempfile::TempDir,
    state: Arc<HubState>,
    app: Router,
}

async fn fixture() -> anyhow::Result<Fixture> {
    let dir = tempfile::tempdir()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
    }
    let issuer = Issuer::load_or_create(dir.path())?;
    let pool = database::open(dir.path(), &issuer).await?;
    let auth = auth::AuthService::with_provider(pool.clone(), ORIGIN.parse()?, None);
    let state = Arc::new(HubState {
        database: pool,
        auth: Arc::new(auth),
        issuer,
        smtp_configured: false,
        started: std::time::Instant::now(),
    });
    Ok(Fixture {
        _dir: dir,
        app: web::router(state.clone()),
        state,
    })
}

impl Fixture {
    async fn email_user(&self, address: &str) -> anyhow::Result<Session> {
        let user = store::upsert_email_identity(&self.state.database, address).await?;
        self.session(user).await
    }
    async fn github_user(&self) -> anyhow::Result<Session> {
        let profile = GitHubProfile {
            id: 123,
            login: "person".into(),
            name: Some("Person".into()),
            avatar_url: Some(GITHUB_AVATAR.into()),
        };
        let user = store::upsert_identity(&self.state.database, &profile).await?;
        self.session(user).await
    }
    async fn session(&self, user: User) -> anyhow::Result<Session> {
        let (token, csrf) = store::create_session(&self.state.database, &user.user_id).await?;
        Ok(Session { user, token, csrf })
    }
    async fn send(&self, request: Request<Body>) -> anyhow::Result<Response<Body>> {
        Ok(self.app.clone().oneshot(request).await?)
    }
    /// A well-formed request; callers override pieces to break it.
    fn change<'a>(
        &'a self,
        method: Method,
        session: Option<&Session>,
        csrf: Option<&str>,
        origin: Option<&str>,
        content_type: &str,
        body: Vec<u8>,
    ) -> impl std::future::Future<Output = anyhow::Result<Response<Body>>> + use<'a> {
        let mut request = Request::builder()
            .method(method)
            .uri("/v1/account/avatar")
            .header("content-type", content_type);
        if let Some(session) = session {
            request = request.header("cookie", format!("__Host-vnox_session={}", session.token));
        }
        if let Some(csrf) = csrf {
            request = request.header("x-csrf-token", csrf);
        }
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        async move { self.send(request.body(Body::from(body))?).await }
    }
    async fn upload(
        &self,
        session: &Session,
        content_type: &str,
        body: Vec<u8>,
    ) -> anyhow::Result<Response<Body>> {
        self.change(
            Method::POST,
            Some(session),
            Some(&session.csrf),
            Some(ORIGIN),
            content_type,
            body,
        )
        .await
    }
    async fn remove(&self, session: &Session) -> anyhow::Result<Response<Body>> {
        self.change(
            Method::DELETE,
            Some(session),
            Some(&session.csrf),
            Some(ORIGIN),
            "application/json",
            Vec::new(),
        )
        .await
    }
    async fn get(&self, path: &str) -> anyhow::Result<Response<Body>> {
        self.send(Request::builder().uri(path).body(Body::empty())?)
            .await
    }
    async fn session_avatar(&self, session: &Session) -> anyhow::Result<serde_json::Value> {
        let response = self
            .send(
                Request::builder()
                    .uri("/v1/auth/session")
                    .header("cookie", format!("__Host-vnox_session={}", session.token))
                    .body(Body::empty())?,
            )
            .await?;
        Ok(json(response).await?["user"]["avatar_url"].clone())
    }
    async fn avatar_rows(&self) -> anyhow::Result<i64> {
        sqlx::query_scalar("SELECT COUNT(*) FROM avatars")
            .fetch_one(&self.state.database)
            .await
            .map_err(Into::into)
    }
}

async fn json(response: Response<Body>) -> anyhow::Result<serde_json::Value> {
    Ok(serde_json::from_slice(
        &to_bytes(response.into_body(), 1 << 20).await?,
    )?)
}
async fn bytes(response: Response<Body>) -> anyhow::Result<Vec<u8>> {
    Ok(to_bytes(response.into_body(), 1 << 22).await?.to_vec())
}

fn picture(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
    })
}
fn png(width: u32, height: u32) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(
        picture(width, height).as_raw(),
        width,
        height,
        ExtendedColorType::Rgb8,
    )?;
    Ok(out)
}
fn jpeg(width: u32, height: u32) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut out).write_image(
        picture(width, height).as_raw(),
        width,
        height,
        ExtendedColorType::Rgb8,
    )?;
    Ok(out)
}
fn webp(width: u32, height: u32) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out).write_image(
        picture(width, height).as_raw(),
        width,
        height,
        ExtendedColorType::Rgb8,
    )?;
    Ok(out)
}
/// Inserts an EXIF APP1 segment carrying `marker` right after the JPEG start marker.
fn with_exif(jpeg: &[u8], marker: &str) -> Vec<u8> {
    let mut payload = b"Exif\0\0".to_vec();
    payload.extend_from_slice(marker.as_bytes());
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(&jpeg[2..]);
    out
}
fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
/// Inserts an ancillary chunk before IEND.
fn with_chunk(png: &[u8], kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let end = png.len() - 12;
    let mut out = png[..end].to_vec();
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
    out.extend_from_slice(&png[end..]);
    out
}
/// Rewrites the IHDR size of a PNG and fixes its CRC: a tiny file that claims huge pixels.
fn claim_size(png: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut out = png.to_vec();
    out[16..20].copy_from_slice(&width.to_be_bytes());
    out[20..24].copy_from_slice(&height.to_be_bytes());
    let crc = crc32(&out[12..29]);
    out[29..33].copy_from_slice(&crc.to_be_bytes());
    out
}
fn chunk_names(png: &[u8]) -> anyhow::Result<Vec<String>> {
    let mut names = Vec::new();
    let mut at = 8;
    while at + 8 <= png.len() {
        let length = u32::from_be_bytes(png[at..at + 4].try_into()?) as usize;
        names.push(String::from_utf8_lossy(&png[at + 4..at + 8]).into_owned());
        at += 12 + length;
    }
    Ok(names)
}
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

async fn assert_error(
    response: Response<Body>,
    status: StatusCode,
    code: &str,
) -> anyhow::Result<()> {
    assert_eq!(response.status(), status);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(json(response).await?["error"], code);
    Ok(())
}
