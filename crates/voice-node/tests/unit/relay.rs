use super::{
    Duration, UdpSocket, cleanup_stale, new_channel_map, pop_and_relay, push_packet,
    remove_member_from_all, touch_member,
};

use std::net::SocketAddr;
use std::str::FromStr;

fn test_addr(n: u8) -> SocketAddr {
    SocketAddr::from_str(&format!("127.0.0.{n}:5000")).unwrap()
}

#[tokio::test]
async fn push_and_touch_creates_channel() {
    let channels = new_channel_map();
    let addr = test_addr(1);
    touch_member(&channels, 42, addr).await;
    {
        let lock = channels.read().await;
        let state = lock.get(&42).unwrap();
        assert!(state.members.contains_key(&addr));
        assert!(state.streams.is_empty());
    }
}

#[tokio::test]
async fn push_packet_adds_to_jitter() {
    let channels = new_channel_map();
    let addr = test_addr(1);
    touch_member(&channels, 7, addr).await;
    push_packet(&channels, 7, addr, 1, 1000, b"opus data", 0).await;
    {
        let lock = channels.read().await;
        let state = lock.get(&7).unwrap();
        assert_eq!(state.streams.get(&addr).unwrap().len(), 1);
    }
}

#[tokio::test]
async fn remove_member_cleans_up_empty_channel() {
    let channels = new_channel_map();
    let addr = test_addr(1);
    touch_member(&channels, 99, addr).await;
    remove_member_from_all(&channels, &addr).await;
    {
        let lock = channels.read().await;
        assert!(lock.is_empty());
    }
}

#[tokio::test]
async fn remove_member_keeps_non_empty_channel() {
    let channels = new_channel_map();
    let addr1 = test_addr(1);
    let addr2 = test_addr(2);
    touch_member(&channels, 99, addr1).await;
    touch_member(&channels, 99, addr2).await;
    remove_member_from_all(&channels, &addr1).await;
    {
        let lock = channels.read().await;
        let state = lock.get(&99).unwrap();
        assert!(!state.members.contains_key(&addr1));
        assert!(state.members.contains_key(&addr2));
    }
}

#[tokio::test]
async fn cleanup_stale_removes_idle_members() {
    let channels = new_channel_map();
    let addr = test_addr(1);
    touch_member(&channels, 5, addr).await;
    cleanup_stale(&channels, Duration::ZERO).await;
    {
        let lock = channels.read().await;
        assert!(lock.is_empty());
    }
}

#[tokio::test]
async fn simultaneous_speakers_with_same_sequence_both_reach_listener() {
    let channels = new_channel_map();
    let relay = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let listener = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let first_socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let second_socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let first = first_socket.local_addr().unwrap();
    let second = second_socket.local_addr().unwrap();
    touch_member(&channels, 7, first).await;
    touch_member(&channels, 7, second).await;
    touch_member(&channels, 7, listener.local_addr().unwrap()).await;
    push_packet(&channels, 7, first, 1, 1000, b"first", 0).await;
    push_packet(&channels, 7, second, 1, 1000, b"second", 0).await;
    pop_and_relay(&relay, &channels, 100).await;

    let mut received = Vec::new();
    for _ in 0..2 {
        let mut buffer = [0; 32];
        let (len, _) =
            tokio::time::timeout(Duration::from_secs(1), listener.recv_from(&mut buffer))
                .await
                .expect("both speakers must be relayed")
                .unwrap();
        received.push(buffer[..len].to_vec());
    }
    received.sort();
    assert_eq!(received, vec![b"first".to_vec(), b"second".to_vec()]);
    for (speaker, expected) in [
        (&first_socket, b"second".as_slice()),
        (&second_socket, b"first".as_slice()),
    ] {
        let mut buffer = [0; 32];
        let (len, _) = tokio::time::timeout(Duration::from_secs(1), speaker.recv_from(&mut buffer))
            .await
            .expect("speaker must receive the other participant")
            .unwrap();
        assert_eq!(&buffer[..len], expected);
    }
}

#[tokio::test]
async fn departing_speaker_drops_buffered_audio() {
    let channels = new_channel_map();
    let relay = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let listener = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let speaker = test_addr(1);
    touch_member(&channels, 7, speaker).await;
    touch_member(&channels, 7, listener.local_addr().unwrap()).await;
    push_packet(&channels, 7, speaker, 1, 1000, b"departed", 0).await;
    remove_member_from_all(&channels, &speaker).await;
    pop_and_relay(&relay, &channels, 100).await;

    let mut buffer = [0; 32];
    assert!(
        tokio::time::timeout(Duration::from_millis(100), listener.recv_from(&mut buffer))
            .await
            .is_err(),
        "departed speaker must not be relayed"
    );
}

#[test]
fn voice_header_parse_valid() {
    let mut buf = vec![0u8; crate::VOICE_HDR_SIZE];
    buf[0..2].copy_from_slice(&10u16.to_be_bytes());
    buf[4..8].copy_from_slice(&42u32.to_be_bytes());
    buf[12..20].copy_from_slice(&7u64.to_be_bytes());
    let hdr = crate::VoiceHeader::parse(&buf).unwrap();
    assert_eq!(hdr.packet_id, 10);
    assert_eq!(hdr.voice_seq, 42);
    assert_eq!(hdr.channel_id, 7);
}

#[test]
fn voice_header_parse_too_short() {
    assert!(crate::VoiceHeader::parse(&[0; 10]).is_none());
}
