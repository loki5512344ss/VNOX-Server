//! Envelope rules from the LNEx v5 specification.
use prost::Message;
use vnox_proto::v5::{ClientFrame, Error, ErrorCode, ServerFrame, client_frame, server_frame};

#[test]
fn error_response_echoes_the_request_id() {
    let frame = ServerFrame {
        request_id: 42,
        body: Some(server_frame::Body::Error(Error {
            code: ErrorCode::NotSupported as i32,
            message: "unknown body".into(),
            ..Default::default()
        })),
    };
    let decoded = ServerFrame::decode(frame.encode_to_vec().as_slice()).unwrap();
    assert_eq!(decoded.request_id, 42);
    match decoded.body {
        Some(server_frame::Body::Error(e)) => assert_eq!(e.code, ErrorCode::NotSupported as i32),
        other => panic!("unexpected body: {other:?}"),
    }
}

#[test]
fn unknown_body_decodes_as_none_so_the_server_can_answer_not_supported() {
    // Field 99, length-delimited, two bytes: a body this build does not know.
    let mut bytes = ClientFrame {
        request_id: 7,
        body: None,
    }
    .encode_to_vec();
    bytes.extend_from_slice(&[0x9A, 0x06, 0x02, 0xAB, 0xCD]);
    let decoded = ClientFrame::decode(bytes.as_slice()).unwrap();
    assert_eq!(decoded.request_id, 7);
    assert!(decoded.body.is_none());
}

#[test]
fn reserved_legacy_field_is_ignored_in_both_frames() {
    // Field 15, length-delimited, two bytes: the reserved legacy bridge tag.
    let mut client = ClientFrame {
        request_id: 7,
        body: None,
    }
    .encode_to_vec();
    client.extend_from_slice(&[0x7A, 0x02, 0xAB, 0xCD]);
    let decoded = ClientFrame::decode(client.as_slice()).unwrap();
    assert_eq!(decoded.request_id, 7);
    assert!(decoded.body.is_none());

    let mut server = ServerFrame {
        request_id: 7,
        body: None,
    }
    .encode_to_vec();
    server.extend_from_slice(&[0x7A, 0x02, 0xAB, 0xCD]);
    let decoded = ServerFrame::decode(server.as_slice()).unwrap();
    assert_eq!(decoded.request_id, 7);
    assert!(decoded.body.is_none());
}

#[test]
fn ping_fits_the_envelope() {
    let frame = ClientFrame {
        request_id: 1,
        body: Some(client_frame::Body::Ping(vnox_proto::v5::Ping {
            timestamp: 5,
        })),
    };
    let decoded = ClientFrame::decode(frame.encode_to_vec().as_slice()).unwrap();
    assert_eq!(decoded, frame);
}

#[test]
fn unknown_fields_inside_a_known_message_are_ignored() {
    let mut bytes = Error {
        code: ErrorCode::Internal as i32,
        ..Default::default()
    }
    .encode_to_vec();
    bytes.extend_from_slice(&[0xC2, 0x3E, 0x01, 0x00]);
    assert_eq!(
        Error::decode(bytes.as_slice()).unwrap().code,
        ErrorCode::Internal as i32
    );
}
