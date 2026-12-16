//! LNEx v5 content-group message and enum round-trip tests.
#![allow(
    clippy::unwrap_used,
    reason = "integration tests use explicit assertions"
)]
use prost::Message;
use vnox_proto::v5::{ClientFrame, ServerFrame, client_frame, server_frame};

mod events;
mod requests;
mod results;

fn client_round_trip(tag: u32, body: client_frame::Body) {
    let frame = ClientFrame {
        request_id: u64::from(tag),
        body: Some(body),
    };
    let bytes = frame.encode_to_vec();
    assert_eq!(ClientFrame::decode(bytes.as_slice()).unwrap(), frame);
    assert_eq!(frame.encode_to_vec(), bytes);
}

fn server_round_trip(request_id: u64, body: server_frame::Body) {
    let frame = ServerFrame {
        request_id,
        body: Some(body),
    };
    let bytes = frame.encode_to_vec();
    assert_eq!(ServerFrame::decode(bytes.as_slice()).unwrap(), frame);
    assert_eq!(frame.encode_to_vec(), bytes);
}
