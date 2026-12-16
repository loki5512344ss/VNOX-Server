//! End-to-end LNEx v5 device/blob/enrollment/media message group tests.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration tests use explicit assertions"
)]

#[path = "../phase1_support/mod.rs"]
mod db;
mod errors;
#[path = "../v5_devices_cases/pairs_delivery.rs"]
mod pairs_delivery;
#[path = "../v5_devices_cases/pairs_device.rs"]
mod pairs_device;
mod support;
