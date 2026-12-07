//! Compatibility exports for repositories and the gateway channel cache adapter.
pub use crate::domain::channels::cache::ChannelCache;
pub use vnox_storage::*;

#[path = "node_features.rs"]
pub mod node_features;
