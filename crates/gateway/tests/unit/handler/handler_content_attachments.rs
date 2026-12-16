use super::{Ctx, Cursor, MAX_BYTES, PacketId, handle, proto, validate};
use crate::net::io;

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
    for (pid, payload) in [
        (
            PacketId::AttachmentUpload,
            proto::AttachmentUpload {
                request_id: "up".into(),
                channel_id: "private".into(),
                data: vec![1],
            }
            .encode_to_vec(),
        ),
        (
            PacketId::AttachmentFetch,
            proto::AttachmentFetch {
                request_id: "get".into(),
                channel_id: "private".into(),
                attachment_id: "hidden".into(),
            }
            .encode_to_vec(),
        ),
    ] {
        let (mut stream, mut peer) = tokio::io::duplex(4096);
        handle(
            &mut Ctx {
                outbound: &mut crate::net::outbound::SessionSink::new(&mut stream, &mut 0),
                state: &state,
            },
            &session.session_id,
            pid,
            &payload,
        )
        .await?;
        let (_, bytes) = io::read_packet(&mut peer).await?;
        let response = proto::AttachmentResult::decode(bytes.as_slice())?;
        assert_eq!(response.error, "guild membership required");
        assert!(response.data.is_empty());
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
    let upload = proto::AttachmentUpload {
        request_id: "valid".into(),
        channel_id: "public".into(),
        data: png.clone(),
    };
    handle(
        &mut Ctx {
            outbound: &mut crate::net::outbound::SessionSink::new(&mut stream, &mut 0),
            state: &state,
        },
        &session.session_id,
        PacketId::AttachmentUpload,
        &upload.encode_to_vec(),
    )
    .await?;
    let (_, bytes) = io::read_packet(&mut peer).await?;
    let accepted = proto::AttachmentResult::decode(bytes.as_slice())?;
    assert!(accepted.error.is_empty(), "{}", accepted.error);
    assert!(!accepted.attachment_id.is_empty());
    let announced = broadcasts.recv().await?;
    assert_eq!(announced.channel_id.as_deref(), Some("public"));
    let encoded = crate::net::outbound::encode(&announced.data, 0);
    let frame = crate::proto::v5::ServerFrame::decode(&encoded[4..])?;
    let Some(crate::proto::v5::server_frame::Body::Legacy(legacy)) = frame.body else {
        anyhow::bail!("expected Legacy frame");
    };
    let message = proto::ChatMessage::decode(legacy.payload.as_slice())?;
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
    let fetch = proto::AttachmentFetch {
        request_id: "fetch".into(),
        channel_id: "public".into(),
        attachment_id: accepted.attachment_id,
    };
    handle(
        &mut Ctx {
            outbound: &mut crate::net::outbound::SessionSink::new(&mut stream, &mut 0),
            state: &state,
        },
        &recipient.session_id,
        PacketId::AttachmentFetch,
        &fetch.encode_to_vec(),
    )
    .await?;
    let (_, bytes) = io::read_packet(&mut peer).await?;
    let fetched = proto::AttachmentResult::decode(bytes.as_slice())?;
    assert!(fetched.error.is_empty(), "{}", fetched.error);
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
use super::Result;
use prost::Message;
