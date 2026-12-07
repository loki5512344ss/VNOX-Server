// Frozen pre-Phase-1 v4 wire schemas: intentionally no new capability tags.
#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct LegacyAuth {
    #[prost(bytes = "vec", tag = "1")]
    pub client_pubkey: Vec<u8>,
    #[prost(string, tag = "2")]
    pub nickname: String,
    #[prost(string, tag = "3")]
    pub lnex_version: String,
    #[prost(bytes = "vec", tag = "4")]
    pub signature: Vec<u8>,
    #[prost(bytes = "vec", tag = "6")]
    pub account_proof: Vec<u8>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct LegacySession {
    #[prost(string, tag = "1")]
    pub session_id: String,
    #[prost(string, tag = "2")]
    pub token: String,
    #[prost(int64, tag = "3")]
    pub expires_at: i64,
    #[prost(bool, tag = "4")]
    pub node_admin: bool,
    #[prost(bool, tag = "5")]
    pub live_profiles: bool,
    #[prost(bool, tag = "6")]
    pub node_settings: bool,
    #[prost(bool, tag = "7")]
    pub channel_structure: bool,
    #[prost(bool, tag = "8")]
    pub forums: bool,
}
