//! SQLite and PostgreSQL repositories shared by server services.

// Retain the module namespace used by the existing private unit tests.
pub mod domain;
pub use domain::storage::*;
pub use vnox_proto as proto;
