#[path = "central/mod.rs"]
pub mod central;
#[path = "channel/access.rs"]
pub mod channel;
#[path = "chat/mod.rs"]
pub mod chat;
#[path = "content/mod.rs"]
pub mod content;
#[path = "../dispatch/deliver.rs"]
pub mod deliver;
#[path = "devices/mod.rs"]
pub mod devices;
#[path = "direct_message/mod.rs"]
pub mod direct_message;
#[path = "../dispatch/dispatch.rs"]
pub mod dispatch;
#[path = "e2ee/mod.rs"]
pub mod e2ee;
#[path = "content/forum/forum.rs"]
pub mod forum;
#[path = "friends/mod.rs"]
pub mod friends;
#[path = "guild/mod.rs"]
pub mod guild;
#[path = "node/settings.rs"]
pub mod node_settings;
#[path = "social/profile/profile.rs"]
pub mod profile;
#[path = "social/mod.rs"]
pub mod social;

pub use crate::net::outbound::run_session;
pub use dispatch::dispatch;

use crate::net::state::State;

pub struct Ctx<'a, S: crate::net::outbound::MessageSink> {
    pub outbound: &'a mut S,
    pub state: &'a State,
}
