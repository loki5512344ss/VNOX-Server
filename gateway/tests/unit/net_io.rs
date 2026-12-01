
use super::{FrameReader, PacketId};

fn frame(seq: u32, flags: u16, body: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&(PacketId::Ping as u16).to_be_bytes());
    bytes.extend_from_slice(&flags.to_be_bytes());
    bytes.extend_from_slice(&seq.to_be_bytes());
    bytes.extend_from_slice(&(body.len() as u32).to_be_bytes());
    bytes.extend_from_slice(body);
    bytes
}

#[tokio::test]
async fn cancelled_partial_read_preserves_framing_and_rejects_replay() {
    let bytes = frame(1, 0, b"ping");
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
    let (_, body) = reader.read(&mut server).await.unwrap();
    assert_eq!(body, b"ping");
    peer.write_all(&bytes).await.unwrap();
    assert!(reader.read(&mut server).await.is_err());
}

#[tokio::test]
async fn legacy_encrypted_flag_is_rejected() {
    let bytes = frame(1, crate::proto::flags::ENCRYPTED, b"0123456789abcdef");
    let (mut server, mut peer) = tokio::io::duplex(128);
    peer.write_all(&bytes).await.unwrap();
    let error = FrameReader::default().read(&mut server).await.unwrap_err();
    assert!(error.to_string().contains("flags"));
}

#[tokio::test]
async fn out_of_order_sequence_is_rejected() {
    let bytes = frame(2, 0, b"");
    let (mut server, mut peer) = tokio::io::duplex(128);
    peer.write_all(&bytes).await.unwrap();
    assert!(FrameReader::default().read(&mut server).await.is_err());
}
use tokio::io::AsyncWriteExt;
