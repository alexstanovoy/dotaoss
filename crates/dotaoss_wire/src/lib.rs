//! Ordered, bounded game connections. Drivers supply the carrier and clock.
//! Seat policy and the meaning of game commands belong to the host.
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable
)]

#[cfg(all(feature = "server", target_arch = "wasm32"))]
compile_error!("dotaoss_wire/server is not supported on wasm32");

mod frame;
mod unpack;
pub use unpack::Unpacker;
#[cfg(all(
    feature = "server",
    not(target_arch = "wasm32"),
    any(test, feature = "test-support")
))]
pub mod memory;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod server;

pub mod client;
mod handshake;
pub mod latency;
pub mod limits;
pub mod ping;
pub mod receipts;
pub mod time;
pub mod transport;

pub use handshake::*;
pub use ping::*;
pub use receipts::*;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub use time::Clock;
pub use time::{MonoTime, VirtualClock};
pub use transport::*;

pub mod inbox;
mod weight;
pub use inbox::{Inbox, InboxOverflow};
pub use weight::message_weight;

#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub mod redial;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub mod socket;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub use redial::Redial;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub use socket::*;
#[cfg(all(feature = "tokio", not(target_arch = "wasm32")))]
pub mod tokio_client;
#[cfg(all(feature = "tokio", not(target_arch = "wasm32")))]
pub use tokio_client::AsyncLink;

#[cfg(all(
    test,
    not(target_arch = "wasm32"),
    any(feature = "native", feature = "server")
))]
fn test_config() -> ClientConfig {
    ClientConfig {
        build_id: [0x25; 32],
    }
}

mod live;
pub use live::{LinkEnd, LiveLink};
#[cfg(all(target_arch = "wasm32", feature = "web"))]
mod web;
#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub use web::WebSocketLink;
