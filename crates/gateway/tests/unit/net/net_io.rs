use super::FrameReader;
use prost::Message;
use tokio::io::AsyncWriteExt;
use vnox_proto::v5::{ClientFrame, client_frame};

fn frame(request_id: u64, body: client_frame::Body) -> Vec<u8> {
    let encoded = ClientFrame {
        request_id,
        body: Some(body),
    }
    .encode_to_vec();
    let mut bytes = (encoded.len() as u32).to_be_bytes().to_vec();
    bytes.extend_from_slice(&encoded);
    bytes
}

#[tokio::test]
async fn cancelled_partial_read_preserves_framing() {
    let bytes = frame(
        1,
        client_frame::Body::Ping(vnox_proto::v5::Ping { timestamp: 7 }),
    );
    let (mut server, mut peer) = tokio::io::duplex(128);
    let mut reader = FrameReader::default();
    peer.write_all(&bytes[..5]).await.unwrap();
    assert!(
        tokio::time::timeout(
            std::time::Duration::from_millis(2),
            reader.read(&mut server)
        )
        .await
        .is_err()
    );
    peer.write_all(&bytes[5..]).await.unwrap();
    let decoded = reader.read(&mut server).await.unwrap();
    assert_eq!(decoded.request_id, 1);
    assert!(matches!(
        decoded.body,
        Some(client_frame::Body::Ping(vnox_proto::v5::Ping {
            timestamp: 7
        }))
    ));
}

#[tokio::test]
async fn zero_length_and_malformed_bodies_are_rejected() {
    let (mut server, mut peer) = tokio::io::duplex(128);
    peer.write_all(&0u32.to_be_bytes()).await.unwrap();
    let error = FrameReader::default().read(&mut server).await.unwrap_err();
    assert!(error.to_string().contains("empty frame"));

    let (mut server, mut peer) = tokio::io::duplex(128);
    peer.write_all(&4u32.to_be_bytes()).await.unwrap();
    peer.write_all(&[0xff, 0xff, 0xff, 0xff]).await.unwrap();
    assert!(FrameReader::default().read(&mut server).await.is_err());
}

#[tokio::test]
async fn oversized_length_is_rejected_from_the_prefix() {
    let (mut server, mut peer) = tokio::io::duplex(128);
    peer.write_all(&4_194_305u32.to_be_bytes()).await.unwrap();
    let result = tokio::time::timeout(
        std::time::Duration::from_millis(50),
        FrameReader::default().read(&mut server),
    )
    .await
    .expect("prefix alone must be enough to reject");
    assert!(result.is_err());
}
