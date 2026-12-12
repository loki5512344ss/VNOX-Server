#[path = "admin/mod.rs"]
pub mod admin;
#[path = "bootstrap/mod.rs"]
pub mod bootstrap;
#[path = "central/mod.rs"]
pub mod central;
#[path = "domain/mod.rs"]
pub mod domain;
#[path = "handler/mod.rs"]
pub mod handler;
#[path = "media/runtime.rs"]
pub mod media;
#[path = "net/mod.rs"]
pub mod net;
pub mod proto;
#[path = "net/listener/tls.rs"]
pub mod tls;
#[path = "webhooks/mod.rs"]
pub mod webhooks;

#[path = "bootstrap/runner.rs"]
mod runner;
pub use runner::run;
