//! Frame rules from the LNEx v5 specification: 4-byte big-endian length, 4 MiB limit.
use vnox_proto::v5::frame::{FrameError, MAX_FRAME_LEN, encode_frame, parse_frame_len};

#[test]
fn frame_is_big_endian_length_then_body() {
    let frame = encode_frame(&[0xAA, 0xBB, 0xCC]).unwrap();
    assert_eq!(frame, vec![0, 0, 0, 3, 0xAA, 0xBB, 0xCC]);
}

#[test]
fn length_limit_is_four_mebibytes() {
    assert_eq!(MAX_FRAME_LEN, 4_194_304);
}

#[test]
fn frame_at_the_limit_is_accepted_and_one_byte_more_is_rejected() {
    assert_eq!(parse_frame_len(4_194_304u32.to_be_bytes()), Ok(4_194_304));
    assert_eq!(
        parse_frame_len(4_194_305u32.to_be_bytes()),
        Err(FrameError::TooLarge(4_194_305))
    );
}

#[test]
fn zero_length_is_rejected_on_read_and_write() {
    assert_eq!(parse_frame_len([0, 0, 0, 0]), Err(FrameError::Empty));
    assert_eq!(encode_frame(&[]), Err(FrameError::Empty));
}

#[test]
fn oversized_body_is_not_encoded() {
    let body = vec![0u8; MAX_FRAME_LEN as usize + 1];
    assert_eq!(
        encode_frame(&body),
        Err(FrameError::TooLarge(MAX_FRAME_LEN + 1))
    );
}

#[test]
fn length_round_trips() {
    let frame = encode_frame(&[7u8; 300]).unwrap();
    let prefix: [u8; 4] = frame[..4].try_into().unwrap();
    assert_eq!(parse_frame_len(prefix), Ok(300));
    assert_eq!(frame.len(), 304);
}
