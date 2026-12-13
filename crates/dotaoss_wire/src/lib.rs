//! Ordered, bounded game connections. Drivers supply the carrier and clock.
//! Seat policy and the meaning of game commands belong to the host.
#![forbid(unsafe_code)]

mod frame;
mod unpack;
pub use unpack::Unpacker;
#[cfg(not(target_arch = "wasm32"))]
pub mod memory;
#[cfg(not(target_arch = "wasm32"))]
pub mod server;

pub mod client;
mod handshake;
pub mod latency;
pub mod limits;
pub mod ping;
pub mod receipts;
pub mod transport;

pub use handshake::*;
pub use ping::*;
pub use receipts::*;
pub use transport::*;

pub mod inbox;
mod weight;
pub use inbox::{Inbox, InboxOverflow};
pub use weight::message_weight;

#[cfg(not(target_arch = "wasm32"))]
pub mod redial;
#[cfg(not(target_arch = "wasm32"))]
pub mod socket;
#[cfg(not(target_arch = "wasm32"))]
pub use redial::Redial;
#[cfg(not(target_arch = "wasm32"))]
pub use socket::*;

#[cfg(all(test, not(target_arch = "wasm32")))]
fn test_config() -> ClientConfig {
    ClientConfig {
        wire: 37,
        full: dotaoss_proto::CataloguePrefix {
            items: 10,
            digest: 100,
        },
        prefix: |_| None,
    }
}

mod live;
pub use live::{LinkEnd, LiveLink};
#[cfg(all(target_arch = "wasm32", feature = "web"))]
mod web;
#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub use web::WebSocketLink;
