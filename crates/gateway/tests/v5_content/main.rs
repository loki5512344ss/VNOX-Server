//! End-to-end LNEx v5 content-group acceptance tests.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration tests use explicit assertions"
)]

#[path = "../phase1_support/mod.rs"]
mod db;
mod errors;
mod events;
#[path = "../v5_content_extra/fetch.rs"]
mod fetch_attachment;
#[path = "../v5_content_cases/pairs_content.rs"]
mod pairs_content;
#[path = "../v5_content_cases/pairs_guild.rs"]
mod pairs_guild;
#[path = "../v5_content_cases/pairs_invites.rs"]
mod pairs_invites;
#[path = "../v5_content_cases/pairs_roles.rs"]
mod pairs_roles;
mod support;
