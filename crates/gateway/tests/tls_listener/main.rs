//! Black box tests of the gateway TCP listener: TLS 1.3 only, ALPN, legacy rejection,
//! certificate fingerprint and the channel bound LNEx v5 handshake.

include!("main_cases/part_1.rs");
include!("main_cases/part_2.rs");
