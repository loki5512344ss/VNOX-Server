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
    pub async fn dispatch_only(&mut self, state: &State, sid: &str, pid: PacketId, bytes: &[u8]) {
        self.dispatch_legacy(state, sid, pid, bytes).await;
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
    pub async fn receive(&mut self) -> (PacketId, Vec<u8>) {
        let (header, payload) = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            io::read_packet(&mut self.peer),
        )
        .await
        .unwrap()
        .unwrap();
        let id = PacketId::from_u16(header.packet_id).expect("known packet id");
        (id, payload)
    }
    pub async fn call(
        &mut self,
        state: &State,
        sid: &str,
        pid: PacketId,
        bytes: &[u8],
        dispatch: bool,
    ) -> (PacketId, Vec<u8>) {
        assert!(dispatch, "only dispatch path keeps legacy packet callers");
        self.dispatch_legacy(state, sid, pid, bytes).await;
        self.receive().await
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
