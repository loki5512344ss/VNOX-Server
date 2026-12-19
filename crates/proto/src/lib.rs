pub mod v5;

pub mod lnex {
    include!(concat!(env!("OUT_DIR"), "/lnex.rs"));
}

pub use lnex::*;
pub use v5::{Ping, Pong, Session};
