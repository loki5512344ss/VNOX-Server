pub fn d_ok(r: DeviceResult) -> device_reply::Body {
    match r.outcome.unwrap() {
        device_result::Outcome::Result(r) => r.body.unwrap(),
        other => panic!("{other:?}"),
    }
}
pub fn q_ok(r: ToDeviceResult) -> to_device_reply::Body {
    match r.outcome.unwrap() {
        to_device_result::Outcome::Result(r) => r.body.unwrap(),
        other => panic!("{other:?}"),
    }
}
pub fn b_ok(r: OpaqueBlobResult) -> opaque_blob_reply::Body {
    match r.outcome.unwrap() {
        opaque_blob_result::Outcome::Result(r) => r.body.unwrap(),
        other => panic!("{other:?}"),
    }
}
pub fn safe_error(e: Phase1Error, code: i32) {
    assert_eq!(e.code, code, "{e:?}");
    assert!(!e.message.is_empty());
    assert!(e.message.is_ascii() && e.message.len() <= 160);
    assert!(!e.message.contains("SQL") && !e.message.contains("sqlite"));
}
pub fn d_err(r: DeviceResult, code: i32) {
    match r.outcome.unwrap() {
        device_result::Outcome::Error(e) => safe_error(e, code),
        other => panic!("{other:?}"),
    }
}
pub fn q_err(r: ToDeviceResult, code: i32) {
    match r.outcome.unwrap() {
        to_device_result::Outcome::Error(e) => safe_error(e, code),
        other => panic!("{other:?}"),
    }
}
pub fn b_err(r: OpaqueBlobResult, code: i32) {
    match r.outcome.unwrap() {
        opaque_blob_result::Outcome::Error(e) => safe_error(e, code),
        other => panic!("{other:?}"),
    }
}
