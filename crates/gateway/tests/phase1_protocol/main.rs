#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test fixtures use assertions and shared helpers"
)]
#[path = "../phase1_support/mod.rs"]
mod phase1_support;
include!("main_cases/part_1.rs");
include!("main_cases/part_2.rs");
