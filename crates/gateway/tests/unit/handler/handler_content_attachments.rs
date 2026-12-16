use super::{Ctx, Cursor, MAX_BYTES, Request, Result, handle, validate};
use crate::net::io;
use crate::proto::v5::{self, FetchAttachment, UploadAttachment, server_frame};
use prost::Message;

fn error_code(error: &v5::Error) -> v5::ErrorCode {
    v5::codes::error_code_or_internal(error.code)
}

#[tokio::test]
async fn authenticated_upload_broadcast_fetch_and_revoked_membership() -> Result<()> {
    use crate::{
        domain::{channels, session},
        net::state::State,
    };
    use std::sync::{Arc, atomic::AtomicUsize};
    let storage = crate::domain::storage::Storage::connect_sqlite(":memory:").await?;
    let config = toml::from_str(include_str!("../../../../../dev/config.toml"))?;
    let dir = std::env::temp_dir().join(format!("vnox-attachment-auth-{}", uuid::Uuid::new_v4()));
    let identity = crate::bootstrap::server_identity::ServerIdentity::load_or_generate(&dir)?;
    std::fs::remove_file(dir.join("server_identity.json"))?;
    std::fs::remove_dir(dir)?;
    let (broadcast, _) = tokio::sync::broadcast::channel(16);
    let state = State::new(
        session::new_store(),
        channels::new_store(),
        Arc::new(storage),
        Arc::new(config),
        Arc::new(identity),
        broadcast,
        crate::admin::metrics::Metrics::new(),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        None,
    );
    let guild = state.storage.create_guild("owner", "private").await?;
    channels::create(
        &state.channels,
        "private",
        "Private",
        channels::ChannelKind::Text,
        Some(guild),
    )
    .await;
    let session = session::create(&state.sessions, "outsider".into(), "Outsider".into()).await;
    // Model a stale channel field after permission revocation: current guild membership must still be checked.
    state
        .sessions
        .write()
        .await
        .get_mut(&session.session_id)
        .expect("test session exists")
        .channel_id = Some("private".into());
    for request in [
        Request::Upload(UploadAttachment {
            channel_id: "private".into(),
            data: vec![1],
        }),
        Request::Fetch(FetchAttachment {
            channel_id: "private".into(),
            attachment_id: "hidden".into(),
        }),
    ] {
        let (mut stream, mut peer) = tokio::io::duplex(4096);
        let mut seq = 0;
        handle(
            &mut Ctx {
                outbound: &mut crate::net::outbound::SessionSink::new(&mut stream, &mut seq),
                state: &state,
            },
            &session.session_id,
            request,
        )
        .await?;
        let frame = io::read_server_frame(&mut peer).await?;
        let Some(server_frame::Body::Error(error)) = frame.body else {
            anyhow::bail!("expected top-level Error");
        };
        assert_eq!(error_code(&error), v5::ErrorCode::Forbidden);
        assert_eq!(error.message, "guild membership required");
    }
    // A valid public-channel upload is persisted, announced, and fetchable by another joined participant.
    channels::create(
        &state.channels,
        "public",
        "Public",
        channels::ChannelKind::Text,
        None,
    )
    .await;
    state
        .sessions
        .write()
        .await
        .get_mut(&session.session_id)
        .expect("test session exists")
        .channel_id = Some("public".into());
    let mut broadcasts = state.broadcast.subscribe();
    let mut png = Cursor::new(Vec::new());
    image::RgbaImage::new(2, 2).write_to(&mut png, image::ImageFormat::Png)?;
    let png = png.into_inner();
    let (mut stream, mut peer) = tokio::io::duplex(8192);
    let mut seq = 0;
    let upload = UploadAttachment {
        channel_id: "public".into(),
        data: png.clone(),
    };
    handle(
        &mut Ctx {
            outbound: &mut crate::net::outbound::SessionSink::new(&mut stream, &mut seq),
            state: &state,
        },
        &session.session_id,
        Request::Upload(upload),
    )
    .await?;
    let frame = io::read_server_frame(&mut peer).await?;
    assert_eq!(frame.request_id, 0);
    let Some(server_frame::Body::UploadAttachmentResult(accepted)) = frame.body else {
        anyhow::bail!("expected UploadAttachmentResult");
    };
    assert_eq!(accepted.channel_id, "public");
    assert!(!accepted.attachment_id.is_empty());
    assert_eq!(accepted.mime, "image/png");
    let announced = broadcasts.recv().await?;
    assert_eq!(announced.channel_id.as_deref(), Some("public"));
    let encoded = crate::net::outbound::encode(&announced.data, 0);
    let frame = v5::ServerFrame::decode(&encoded[4..])?;
    let Some(server_frame::Body::Legacy(legacy)) = frame.body else {
        anyhow::bail!("expected Legacy frame");
    };
    let message = crate::proto::ChatMessage::decode(legacy.payload.as_slice())?;
    assert_eq!(
        message.content,
        format!("vnox-attachment:{}", accepted.attachment_id)
    );
    assert_eq!(message.sender_id, "outsider");
    let recipient = session::create(&state.sessions, "recipient".into(), "Recipient".into()).await;
    state
        .sessions
        .write()
        .await
        .get_mut(&recipient.session_id)
        .expect("recipient exists")
        .channel_id = Some("public".into());
    let fetch = FetchAttachment {
        channel_id: "public".into(),
        attachment_id: accepted.attachment_id.clone(),
    };
    handle(
        &mut Ctx {
            outbound: &mut crate::net::outbound::SessionSink::new(&mut stream, &mut seq),
            state: &state,
        },
        &recipient.session_id,
        Request::Fetch(fetch),
    )
    .await?;
    let frame = io::read_server_frame(&mut peer).await?;
    let Some(server_frame::Body::FetchAttachmentResult(fetched)) = frame.body else {
        anyhow::bail!("expected FetchAttachmentResult");
    };
    assert_eq!(fetched.channel_id, "public");
    assert_eq!(fetched.attachment_id, accepted.attachment_id);
    assert_eq!(fetched.mime, "image/png");
    assert_eq!(fetched.data, png);
    Ok(())
}
#[test]
fn rejects_empty_oversized_and_unknown_images() {
    assert!(validate(&[]).is_err());
    assert!(validate(&vec![0; MAX_BYTES + 1]).is_err());
    assert!(validate(b"not an image").is_err());
}
#[test]
fn bounds_dimensions_and_gif_frame_count() {
    let image = image::RgbaImage::new(4097, 1);
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode wide test image");
    assert!(validate(bytes.get_ref()).is_err());
    let make_gif = |count| {
        let mut data = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut data);
            for _ in 0..count {
                encoder
                    .encode_frame(image::Frame::new(image::RgbaImage::new(1, 1)))
                    .expect("encode gif frame");
            }
        }
        data
    };
    assert_eq!(
        validate(&make_gif(2)).expect("valid animated gif"),
        "image/gif"
    );
    assert!(validate(&make_gif(121)).is_err());
}
#[test]
fn validates_real_png_and_rejects_truncation() {
    let image = image::RgbaImage::new(2, 2);
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode test png");
    assert_eq!(validate(bytes.get_ref()).expect("valid png"), "image/png");
    assert!(validate(&bytes.get_ref()[..24]).is_err());
}
