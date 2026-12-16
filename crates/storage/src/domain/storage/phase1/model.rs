//! Internal storage/handler model. Its wire layout is frozen because persisted
//! receipts encode `DeviceReply` and `ToDeviceReply` verbatim.
use ::prost::alloc::string::String;
use ::prost::alloc::vec::Vec;

#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DeviceBundle {
    #[prost(bytes = "vec", tag = "1")]
    pub identity_ed25519: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub identity_curve25519: Vec<u8>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct PublicDevice {
    #[prost(string, tag = "1")]
    pub account_id: String,
    #[prost(string, tag = "2")]
    pub device_id: String,
    #[prost(message, optional, tag = "3")]
    pub bundle: Option<DeviceBundle>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct PublicPrekey {
    #[prost(string, tag = "1")]
    pub key_id: String,
    #[prost(bytes = "vec", tag = "2")]
    pub key: Vec<u8>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DeviceRegister {
    #[prost(message, optional, tag = "1")]
    pub bundle: Option<DeviceBundle>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DeviceList {
    #[prost(string, tag = "1")]
    pub account_id: String,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DevicePublishPrekeys {
    #[prost(message, repeated, tag = "1")]
    pub prekeys: Vec<PublicPrekey>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DeviceClaimPrekey {
    #[prost(string, tag = "1")]
    pub account_id: String,
    #[prost(string, tag = "2")]
    pub device_id: String,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DevicePrekeyCount {}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DeviceRequest {
    #[prost(string, tag = "1")]
    pub request_id: String,
    #[prost(oneof = "device_request::Body", tags = "2, 3, 4, 5, 6")]
    pub body: Option<device_request::Body>,
}
pub mod device_request {
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        #[prost(message, tag = "2")]
        Register(super::DeviceRegister),
        #[prost(message, tag = "3")]
        List(super::DeviceList),
        #[prost(message, tag = "4")]
        PublishPrekeys(super::DevicePublishPrekeys),
        #[prost(message, tag = "5")]
        ClaimPrekey(super::DeviceClaimPrekey),
        #[prost(message, tag = "6")]
        PrekeyCount(super::DevicePrekeyCount),
    }
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DeviceRegisterReply {
    #[prost(message, optional, tag = "1")]
    pub device: Option<PublicDevice>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DeviceListReply {
    #[prost(message, repeated, tag = "1")]
    pub devices: Vec<PublicDevice>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DevicePublishPrekeysReply {
    #[prost(uint32, tag = "1")]
    pub available: u32,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DeviceClaimPrekeyReply {
    #[prost(message, optional, tag = "1")]
    pub device: Option<PublicDevice>,
    #[prost(message, optional, tag = "2")]
    pub prekey: Option<PublicPrekey>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DevicePrekeyCountReply {
    #[prost(uint32, tag = "1")]
    pub available: u32,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct DeviceReply {
    #[prost(oneof = "device_reply::Body", tags = "1, 2, 3, 4, 5")]
    pub body: Option<device_reply::Body>,
}
pub mod device_reply {
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        #[prost(message, tag = "1")]
        Register(super::DeviceRegisterReply),
        #[prost(message, tag = "2")]
        List(super::DeviceListReply),
        #[prost(message, tag = "3")]
        PublishPrekeys(super::DevicePublishPrekeysReply),
        #[prost(message, tag = "4")]
        ClaimPrekey(super::DeviceClaimPrekeyReply),
        #[prost(message, tag = "5")]
        PrekeyCount(super::DevicePrekeyCountReply),
    }
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct ToDeviceSend {
    #[prost(string, tag = "1")]
    pub recipient_account_id: String,
    #[prost(string, tag = "2")]
    pub recipient_device_id: String,
    #[prost(string, tag = "3")]
    pub algorithm: String,
    #[prost(uint32, tag = "4")]
    pub message_type: u32,
    #[prost(bytes = "vec", tag = "5")]
    pub ciphertext: Vec<u8>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct ToDevicePull {
    #[prost(uint32, tag = "1")]
    pub limit: u32,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct ToDeviceAck {
    #[prost(string, repeated, tag = "1")]
    pub delivery_ids: Vec<String>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct ToDeviceRequest {
    #[prost(string, tag = "1")]
    pub request_id: String,
    #[prost(oneof = "to_device_request::Body", tags = "2, 3, 4")]
    pub body: Option<to_device_request::Body>,
}
pub mod to_device_request {
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        #[prost(message, tag = "2")]
        Send(super::ToDeviceSend),
        #[prost(message, tag = "3")]
        Pull(super::ToDevicePull),
        #[prost(message, tag = "4")]
        Ack(super::ToDeviceAck),
    }
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct ToDeviceEnvelope {
    #[prost(string, tag = "1")]
    pub delivery_id: String,
    #[prost(string, tag = "2")]
    pub ordinal: String,
    #[prost(string, tag = "3")]
    pub sender_account_id: String,
    #[prost(string, tag = "4")]
    pub sender_device_id: String,
    #[prost(bytes = "vec", tag = "5")]
    pub sender_key: Vec<u8>,
    #[prost(string, tag = "6")]
    pub algorithm: String,
    #[prost(uint32, tag = "7")]
    pub message_type: u32,
    #[prost(bytes = "vec", tag = "8")]
    pub ciphertext: Vec<u8>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct ToDeviceSendReply {
    #[prost(string, tag = "1")]
    pub delivery_id: String,
    #[prost(string, tag = "2")]
    pub ordinal: String,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct ToDevicePullReply {
    #[prost(message, repeated, tag = "1")]
    pub messages: Vec<ToDeviceEnvelope>,
    #[prost(bool, tag = "2")]
    pub has_more: bool,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct ToDeviceAckReply {
    #[prost(uint32, tag = "1")]
    pub removed: u32,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct ToDeviceReply {
    #[prost(oneof = "to_device_reply::Body", tags = "1, 2, 3")]
    pub body: Option<to_device_reply::Body>,
}
pub mod to_device_reply {
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        #[prost(message, tag = "1")]
        Send(super::ToDeviceSendReply),
        #[prost(message, tag = "2")]
        Pull(super::ToDevicePullReply),
        #[prost(message, tag = "3")]
        Ack(super::ToDeviceAckReply),
    }
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct OpaqueBlobPut {
    #[prost(string, tag = "1")]
    pub key: String,
    #[prost(bytes = "vec", tag = "2")]
    pub ciphertext: Vec<u8>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct OpaqueBlobGet {
    #[prost(string, tag = "1")]
    pub key: String,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct OpaqueBlobDelete {
    #[prost(string, tag = "1")]
    pub key: String,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct OpaqueBlobRequest {
    #[prost(string, tag = "1")]
    pub request_id: String,
    #[prost(oneof = "opaque_blob_request::Body", tags = "2, 3, 4")]
    pub body: Option<opaque_blob_request::Body>,
}
pub mod opaque_blob_request {
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        #[prost(message, tag = "2")]
        Put(super::OpaqueBlobPut),
        #[prost(message, tag = "3")]
        Get(super::OpaqueBlobGet),
        #[prost(message, tag = "4")]
        Delete(super::OpaqueBlobDelete),
    }
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct OpaqueBlobPutReply {
    #[prost(string, tag = "1")]
    pub key: String,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct OpaqueBlobGetReply {
    #[prost(string, tag = "1")]
    pub key: String,
    #[prost(bytes = "vec", tag = "2")]
    pub ciphertext: Vec<u8>,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct OpaqueBlobDeleteReply {
    #[prost(string, tag = "1")]
    pub key: String,
    #[prost(bool, tag = "2")]
    pub removed: bool,
}
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct OpaqueBlobReply {
    #[prost(oneof = "opaque_blob_reply::Body", tags = "1, 2, 3")]
    pub body: Option<opaque_blob_reply::Body>,
}
pub mod opaque_blob_reply {
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        #[prost(message, tag = "1")]
        Put(super::OpaqueBlobPutReply),
        #[prost(message, tag = "2")]
        Get(super::OpaqueBlobGetReply),
        #[prost(message, tag = "3")]
        Delete(super::OpaqueBlobDeleteReply),
    }
}
