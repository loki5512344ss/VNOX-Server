//! Gateway tests for the repository and channel cache boundary.
pub use vnox_storage::{Pool, Storage};

#[cfg(test)]
use crate::proto::{ChatMessagePayload, v5::ForumAuthor};
#[cfg(test)]
use anyhow::Result;

#[cfg(test)]
#[path = "../../../tests/storage/node_features/main.rs"]
mod tests;
