//! End-to-end LNEx v5 social message group tests.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration tests use explicit assertions"
)]

#[path = "../phase1_support/mod.rs"]
mod db;
#[path = "../v5_social_cases/errors.rs"]
mod errors;
#[path = "../v5_social_cases/pairs_dm.rs"]
mod pairs_dm;
#[path = "../v5_social_cases/pairs_social.rs"]
mod pairs_social;
mod presence_pairs;
#[path = "../v5_social_cases/pushes.rs"]
mod pushes;
mod support;
