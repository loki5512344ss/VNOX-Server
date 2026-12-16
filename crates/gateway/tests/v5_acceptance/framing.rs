use super::*;
use std::time::Duration;

#[tokio::test]
async fn oversized_frame_is_rejected_before_reading_body() {
    let (mut peer, mut server) = tokio::io::duplex(64);
    peer.write_all(&4_194_305u32.to_be_bytes()).await.unwrap();
    let result =
        tokio::time::timeout(Duration::from_millis(500), io::read_frame(&mut server)).await;
    let result = result.expect("must reject from the 4-byte prefix without waiting for body");
    assert!(result.is_err(), "L = 4,194,305 must be rejected");
}

#[tokio::test]
async fn zero_length_frame_is_rejected() {
    let (mut peer, mut server) = tokio::io::duplex(64);
    peer.write_all(&0u32.to_be_bytes()).await.unwrap();
    let result =
        tokio::time::timeout(Duration::from_millis(500), io::read_frame(&mut server)).await;
    let result = result.expect("must reject zero length without reading a body");
    assert!(result.is_err(), "L = 0 must be rejected");
}

#[tokio::test]
async fn max_frame_length_is_accepted() {
    let (mut peer, mut server) = tokio::io::duplex(64);
    peer.write_all(&4_194_304u32.to_be_bytes()).await.unwrap();
    // The prefix is valid; the reader now waits for the body.
    let result = tokio::time::timeout(Duration::from_millis(50), io::read_frame(&mut server)).await;
    assert!(result.is_err(), "still waiting for the valid 4 MiB body");
}
