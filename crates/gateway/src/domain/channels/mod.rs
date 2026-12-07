#[path = "ops.rs"]
pub mod ops;

#[path = "cache.rs"]
pub mod cache;

pub use ops::{create, delete, get_channel, join, leave, list, members, rename, set_layout};

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Debug, Clone, PartialEq)]
pub enum ChannelKind {
    Text,
    Voice,
    Category,
    Forum,
}

impl ChannelKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Voice => "voice",
            Self::Category => "category",
            Self::Forum => "forum",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub kind: ChannelKind,
    pub guild_id: Option<String>,
    pub parent_id: Option<String>,
    pub position: i32,
    pub members: HashSet<String>,
}

pub type ChannelStore = Arc<RwLock<HashMap<String, Channel>>>;

pub fn new_store() -> ChannelStore {
    let mut m = HashMap::new();
    m.insert(
        "general".into(),
        Channel {
            id: "general".into(),
            name: "general".into(),
            kind: ChannelKind::Text,
            guild_id: None,
            parent_id: None,
            position: 0,
            members: HashSet::new(),
        },
    );
    m.insert(
        "voice".into(),
        Channel {
            id: "voice".into(),
            name: "voice".into(),
            kind: ChannelKind::Voice,
            guild_id: None,
            parent_id: None,
            position: 0,
            members: HashSet::new(),
        },
    );
    Arc::new(RwLock::new(m))
}
