//! Embedded Central: local issuer identity for self-hosted account admission.
//! Design: `docs/design/embedded-central.md`, contract: `docs/02-protocol/embedded-central.md`.

mod issuer;

pub use issuer::Issuer;

#[cfg(test)]
#[path = "../../tests/unit/central/issuer_tests.rs"]
mod tests;
