#[path = "channel/access.rs"]
pub mod channel;
#[path = "content/mod.rs"]
pub mod content;
#[path = "../dispatch/deliver.rs"]
pub mod deliver;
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
#[path = "phase1/mod.rs"]
pub mod phase1;
#[path = "social/profile/profile.rs"]
pub mod profile;
#[path = "../dispatch/run.rs"]
pub mod run;

pub use dispatch::dispatch;
pub use run::run_session;

use tokio::io::{AsyncRead, AsyncWrite};

use crate::net::state::State;

pub struct Ctx<'a, S: AsyncRead + AsyncWrite + Unpin> {
    pub stream: &'a mut S,
    pub seq: &'a mut u32,
    pub state: &'a State,
}
