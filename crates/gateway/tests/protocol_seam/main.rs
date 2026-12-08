#![allow(clippy::unwrap_used, reason = "wire characterization assertions")]
#[path = "../phase1_handler_support/mod.rs"]
mod support;
use prost::Message;
use support::*;
use tokio::io::AsyncReadExt;
use vnox_gateway::{handler, net::io, proto::*};

mod golden;
mod sink;

async fn frame(peer: &mut tokio::io::DuplexStream) -> Vec<u8> {
    let mut header = [0; 12];
    peer.read_exact(&mut header).await.unwrap();
    let h = PacketHeader::from_bytes(&header);
    let mut bytes = vec![0; h.payload_length as usize];
    peer.read_exact(&mut bytes).await.unwrap();
    [header.as_slice(), &bytes].concat()
}

#[tokio::test]
async fn join_chat_error_and_other_member_have_frozen_wire_bytes() {
    let (storage, path) = db::database().await;
    let s = state(storage).await;
    let actor = db::actor("00000000-0000-4000-8000-000000000001", 1);
    let sid = admit(&s, &actor).await;
    let (mut server, mut peer) = tokio::io::duplex(65536);
    let mut seq = 2;
    let mut ctx = handler::Ctx {
        outbound: &mut vnox_gateway::net::outbound::SessionSink::new(&mut server, &mut seq),
        state: &s,
    };
    let mut events = s.broadcast.subscribe();
    handler::dispatch(
        &mut ctx,
        &sid,
        PacketId::JoinChannel,
        &JoinChannelPayload {
            channel_id: "general".into(),
        }
        .encode_to_vec(),
        "127.0.0.1:9".parse().unwrap(),
    )
    .await
    .unwrap();
    let joined = frame(&mut peer).await;
    assert_eq!(hex::encode(&joined), golden::JOIN);
    let _ = events.recv().await.unwrap();
    let msg = ChatMessagePayload {
        message_id: "00000000-0000-4000-8000-000000000002".into(),
        channel_id: "general".into(),
        content: "hello".into(),
        timestamp: 123,
        sender_id: "spoof".into(),
        ..Default::default()
    };
    handler::dispatch(
        &mut ctx,
        &sid,
        PacketId::ChatMessage,
        &msg.encode_to_vec(),
        "127.0.0.1:9".parse().unwrap(),
    )
    .await
    .unwrap();
    let event = events.recv().await.unwrap();
    let other = admit(&s, &db::actor("00000000-0000-4000-8000-000000000003", 2)).await;
    s.sessions.write().await.get_mut(&other).unwrap().channel_id = Some("general".into());
    let (mut recipient, mut recipient_peer) = tokio::io::duplex(65536);
    handler::deliver::deliver_frame(
        &mut vnox_gateway::net::outbound::SessionSink::new(&mut recipient, &mut 7),
        &other,
        &event,
        &s,
    )
    .await
    .unwrap();
    assert_eq!(hex::encode(frame(&mut recipient_peer).await), golden::CHAT);
    handler::dispatch(
        &mut ctx,
        &sid,
        PacketId::JoinChannel,
        &JoinChannelPayload {
            channel_id: "missing".into(),
        }
        .encode_to_vec(),
        "127.0.0.1:9".parse().unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(hex::encode(frame(&mut peer).await), golden::ERROR);
    close_state(s).await;
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn session_and_legacy_ack_framing_have_frozen_bytes() {
    let (mut server, mut peer) = tokio::io::duplex(4096);
    let mut seq = 1;
    let session = SessionPayload {
        session_id: "s".into(),
        token: "t".into(),
        expires_at: 123,
        ..Default::default()
    };
    io::send_packet(
        &mut server,
        PacketId::Session,
        &mut seq,
        &session.encode_to_vec(),
    )
    .await
    .unwrap();
    assert_eq!(hex::encode(frame(&mut peer).await), golden::SESSION);
    io::send_frame(&mut server, PacketId::DmReadAck, &mut seq, b"{}")
        .await
        .unwrap();
    assert_eq!(hex::encode(frame(&mut peer).await), golden::ACK);
}
