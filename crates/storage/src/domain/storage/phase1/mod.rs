//! Account-bound public devices, durable delivery and private opaque ciphertext.
use super::{Pool, Storage};
use prost::Message;

macro_rules! args { ($($v:expr),* $(,)?) => { &[$(transactions::Value::from($v)),*] }; }
#[path = "blobs/blobs.rs"]
mod blobs;
#[path = "delivery/budgets.rs"]
mod budgets;
#[path = "devices/devices.rs"]
mod devices;
#[path = "model.rs"]
pub mod model;
#[path = "model_results.rs"]
mod model_results;
#[path = "devices/prekeys.rs"]
mod prekeys;
#[path = "delivery/queue.rs"]
mod queue;
#[path = "delivery/receipts.rs"]
mod receipts;
#[path = "backend/schema.rs"]
mod schema;
#[path = "backend/transactions.rs"]
mod transactions;
#[path = "devices/validation.rs"]
mod validation;
pub use model::*;
pub use model_results::*;

/// Trusted identity derived exclusively from an admitted Central session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phase1Actor {
    pub account_id: String,
    pub device_id: String,
}
/// Storage business error kept as a bounded internal code plus safe message.
#[derive(Clone, PartialEq, ::prost::Message)]
pub struct StorageError {
    #[prost(int32, tag = "1")]
    pub code: i32,
    #[prost(string, tag = "2")]
    pub message: String,
}
/// Storage business errors are safe, bounded protocol errors.
pub type Phase1Result<T> = std::result::Result<T, StorageError>;

fn error(code: i32) -> StorageError {
    let message = match code {
        1 => "invalid request",
        3 => "unauthorized",
        4 => "device required",
        5 => "forbidden",
        6 => "not found",
        7 => "conflict",
        8 => "prekey exhausted",
        9 => "quota exceeded",
        10 => "rate limited",
        _ => "storage failure",
    };
    StorageError {
        code,
        message: message.into(),
    }
}
fn internal(_: impl std::fmt::Display) -> StorageError {
    error(11)
}
fn ensure(condition: bool, code: i32) -> Phase1Result<()> {
    if condition { Ok(()) } else { Err(error(code)) }
}
fn wall_ms() -> Phase1Result<i64> {
    let duration = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    budgets::checked_wall_ms(duration.as_millis())
}
fn bounded<T: Message>(value: T) -> Phase1Result<T> {
    ensure(value.encoded_len() <= 1_048_576, 11)?;
    Ok(value)
}
