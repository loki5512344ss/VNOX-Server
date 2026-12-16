//! Internal result envelopes. Handlers never send these on the v5 wire; they are
//! kept for persisted-receipt validation and size checks.
use super::{DeviceReply, OpaqueBlobReply, StorageError, ToDeviceReply};

#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DeviceResult {
    #[prost(string, tag = "1")]
    pub request_id: ::prost::alloc::string::String,
    #[prost(oneof = "device_result::Outcome", tags = "2, 3")]
    pub outcome: Option<device_result::Outcome>,
}
pub mod device_result {
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Outcome {
        #[prost(message, tag = "2")]
        Result(super::DeviceReply),
        #[prost(message, tag = "3")]
        Error(super::StorageError),
    }
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct ToDeviceResult {
    #[prost(string, tag = "1")]
    pub request_id: ::prost::alloc::string::String,
    #[prost(oneof = "to_device_result::Outcome", tags = "2, 3")]
    pub outcome: Option<to_device_result::Outcome>,
}
pub mod to_device_result {
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Outcome {
        #[prost(message, tag = "2")]
        Result(super::ToDeviceReply),
        #[prost(message, tag = "3")]
        Error(super::StorageError),
    }
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct OpaqueBlobResult {
    #[prost(string, tag = "1")]
    pub request_id: ::prost::alloc::string::String,
    #[prost(oneof = "opaque_blob_result::Outcome", tags = "2, 3")]
    pub outcome: Option<opaque_blob_result::Outcome>,
}
pub mod opaque_blob_result {
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Outcome {
        #[prost(message, tag = "2")]
        Result(super::OpaqueBlobReply),
        #[prost(message, tag = "3")]
        Error(super::StorageError),
    }
}
