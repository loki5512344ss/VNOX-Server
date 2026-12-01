//! Account-bound public devices, durable delivery and private opaque ciphertext.
use super::{Pool, Storage};
use crate::proto::Phase1Error;
use prost::Message;

macro_rules! args { ($($v:expr),* $(,)?) => { &[$(transactions::Value::from($v)),*] }; }
mod blobs;
mod budgets;
mod devices;
mod prekeys;
mod queue;
mod receipts;
mod schema;
mod transactions;
mod validation;

/// Trusted identity derived exclusively from an admitted Central session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phase1Actor {
    pub account_id: String,
    pub device_id: String,
}
/// Storage business errors are safe, bounded protocol errors.
pub type Phase1Result<T> = std::result::Result<T, Phase1Error>;

fn error(code: i32) -> Phase1Error {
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
    Phase1Error {
        code,
        message: message.into(),
    }
}
fn internal(_: impl std::fmt::Display) -> Phase1Error {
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
