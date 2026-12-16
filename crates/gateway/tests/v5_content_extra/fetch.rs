use crate::support::{fixture, make_channel, ping, png, send, stop, user_id};
use vnox_gateway::{
    domain::channels::ChannelKind,
    proto::ChatMessage,
    proto::v5::{self, client_frame::Body, server_frame::Body as Out},
};

#[tokio::test]
async fn fetch_attachment_pair_echoes_request_id() {
    let f = fixture(vec![]).await;
    make_channel(&f, "uploads", ChannelKind::Text, None).await;
    f.state
        .sessions
        .write()
        .await
        .get_mut(&f.sid)
        .unwrap()
        .channel_id = Some("uploads".into());
    let data = png();
    let message = ChatMessage {
        message_id: uuid::Uuid::new_v4().to_string(),
        channel_id: "uploads".into(),
        sender_id: user_id(),
        content: "vnox-attachment:attachment-1".into(),
        timestamp: 1,
        edited: false,
        reply_to: None,
    };
    assert!(
        f.state
            .storage
            .save_attachment_message(&message, "attachment-1", "image/png", &data)
            .await
            .unwrap()
    );
    let (task, mut peer) = f.connect();
    let frame = send(
        &mut peer,
        368,
        Body::FetchAttachment(v5::FetchAttachment {
            channel_id: "uploads".into(),
            attachment_id: "attachment-1".into(),
        }),
    )
    .await;
    let Some(Out::FetchAttachmentResult(result)) = frame.body else {
        panic!("expected FetchAttachmentResult");
    };
    assert_eq!(result.channel_id, "uploads");
    assert_eq!(result.attachment_id, "attachment-1");
    assert_eq!(result.mime, "image/png");
    assert_eq!(result.data, data);
    ping(&mut peer, 369).await;
    stop(task, peer).await;
    f.cleanup().await;
}
