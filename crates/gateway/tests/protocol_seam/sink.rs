use super::*;
use vnox_gateway::net::outbound::{MessageSink, ServerMessage, SessionSink};

#[tokio::test]
async fn typed_sink_preserves_bytes_and_waits_for_socket_capacity() {
    let (mut server, mut peer) = tokio::io::duplex(1);
    let mut seq = 2;
    {
        let mut sink = SessionSink::new(&mut server, &mut seq);
        let send = sink.send(ServerMessage::Pong(v5::Pong { timestamp: 42 }));
        tokio::pin!(send);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), &mut send)
                .await
                .is_err()
        );
        let (result, bytes) = tokio::join!(send, frame(&mut peer));
        result.unwrap();
        assert_eq!(hex::encode(bytes), "000000041202082a");
    }
    assert_eq!(seq, 3);
}

#[tokio::test]
async fn typed_sink_propagates_write_failure_and_sequence_exhaustion() {
    let (mut server, peer) = tokio::io::duplex(1);
    drop(peer);
    let mut seq = 2;
    let mut sink = SessionSink::new(&mut server, &mut seq);
    assert!(
        sink.send(ServerMessage::Pong(v5::Pong { timestamp: 42 }))
            .await
            .is_err()
    );
    assert_eq!(seq, 3, "legacy write failure still consumes the sequence");
    let mut seq = u32::MAX;
    let mut sink = SessionSink::new(&mut server, &mut seq);
    assert_eq!(
        sink.send(ServerMessage::Pong(v5::Pong::default()))
            .await
            .unwrap_err()
            .to_string(),
        "session sequence exhausted"
    );
    assert_eq!(seq, u32::MAX);
}
