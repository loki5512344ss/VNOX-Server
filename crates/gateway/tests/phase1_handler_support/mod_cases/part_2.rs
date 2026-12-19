impl Wire {
    pub async fn receive_server_frame(&mut self) -> v5::ServerFrame {
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            io::read_server_frame(&mut self.peer),
        )
        .await
        .unwrap()
        .unwrap()
    }
    pub async fn receive_frame(&mut self) -> v5::ServerFrame {
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            io::read_server_frame(&mut self.peer),
        )
        .await
        .unwrap()
        .unwrap()
    }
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
