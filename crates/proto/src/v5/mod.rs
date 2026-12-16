//! LNEx v5 core: schema types, frame codec, error and capability helpers and the signed
//! handshake byte layout. The contract is `VNOX-Documentation/agent/protocol/v5.md`.
#![allow(
    clippy::large_enum_variant,
    reason = "generated protobuf oneofs include the nested forum event schema"
)]

pub mod codes;
pub mod frame;
pub mod transcript;

include!(concat!(env!("OUT_DIR"), "/lnex.v5.rs"));
