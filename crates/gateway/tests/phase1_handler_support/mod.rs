#![allow(dead_code, reason = "test fixtures use assertions and shared helpers")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test fixtures use assertions and shared helpers"
)]
include!("mod_cases/part_1.rs");
include!("mod_cases/part_2.rs");
mod wire_convert {
    include!("mod_cases/part_3.rs");
}
pub use wire_convert::*;
