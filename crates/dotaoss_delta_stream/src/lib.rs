//! Sends the states of a running application to many listeners, over links that lose and swap packets, and keeps them in logs that
//! can be read from any tick on.
//!
//! It knows states, the steps between them, streams and logs, and nothing of what they are about: a [`Codec`] turns them into bytes.
//! It opens no connection and has no clock. Bytes and times go in, bytes and states come out.
//!
//! - A [`Publisher`] tells every tick once for all who listen, mostly in one datagram: the step from the state before. It keeps the
//!   last steps. A [`Subscriber`] that misses some asks for them, and gets a whole state only where they are gone. So no event is
//!   lost to a short gap, and the tick that is shown never goes back.
//! - [`log`] holds the same frames in chunks that can each be read alone.
//!
//! All that comes from another machine is checked: every number has one form, every limit holds before memory is taken, and nothing
//! a subscriber sends is ever unpacked.
//!
//! ```
//! use std::num::NonZeroU32;
//! use std::sync::Arc;
//! use std::time::Duration;
//!
//! use dotaoss_delta_stream::{
//!     Action, Codec, Delta, FrameLimits, Listener, Publisher, PublisherConfig, Step, StreamError, Subscriber,
//! };
//!
//! /// Counts, one byte a step.
//! struct Counter;
//!
//! impl Codec for Counter {
//!     type State = u8;
//!     const TWO_STEP: bool = false;
//!
//!     fn encode_snapshot(&self, state: &u8, out: &mut Vec<u8>) -> Result<(), StreamError> {
//!         out.push(*state);
//!         Ok(())
//!     }
//!     fn decode_snapshot(&self, bytes: &[u8]) -> Result<u8, StreamError> {
//!         let [state] = bytes else { return Err(StreamError::Codec("not one byte")) };
//!         Ok(*state)
//!     }
//!     fn encode_delta(
//!         &self, _: Option<&u8>, previous: &u8, next: &u8, _: Step, out: &mut Vec<u8>,
//!     ) -> Result<Delta, StreamError> {
//!         if previous == next {
//!             return Ok(Delta::Unchanged);
//!         }
//!         out.push(next.wrapping_sub(*previous));
//!         Ok(Delta::Changed)
//!     }
//!     fn decode_delta(&self, _: Option<&u8>, previous: &u8, _: Step, bytes: &[u8]) -> Result<u8, StreamError> {
//!         self.decode_snapshot(bytes).map(|more| previous.wrapping_add(more))
//!     }
//!     fn advance(&self, state: &u8, _: u32) -> u8 {
//!         *state
//!     }
//! }
//!
//! # fn main() -> Result<(), StreamError> {
//! let now = Duration::ZERO;
//! let mut publisher = Publisher::new(Counter, 0, NonZeroU32::MIN, PublisherConfig::default());
//! let mut listener = Listener::new(now);
//! let mut subscriber = Subscriber::new(Counter, 0, FrameLimits::default());
//! let mut actions = Vec::new();
//!
//! publisher.publish(1, Arc::new(10))?;
//! subscriber.poll(now, &mut actions)?;
//! let Some(Action::Send(question)) = actions.pop() else { panic!("no question") };
//! let answer = publisher.answer(now, &mut listener, &question)?.expect("a state is there");
//! subscriber.on_bytes(now, &answer, &mut actions)?;
//!
//! let told = publisher.publish(2, Arc::new(42))?;
//! subscriber.on_bytes(now, told.plain.expect("it changed").bytes(), &mut actions)?;
//! let Some(Action::Show(shown)) = actions.pop() else { panic!("no state") };
//! assert_eq!((shown.tick, *shown.state), (2, 42));
//! # Ok(())
//! # }
//! ```
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        clippy::string_slice,
        clippy::todo,
        clippy::unreachable,
        clippy::unwrap_used
    )
)]

#[cfg(all(feature = "log-write", target_arch = "wasm32"))]
compile_error!(
    "the feature `log-write` needs the C library of Zstandard, which wasm32 does not have"
);
#[cfg(all(
    any(feature = "quic-client", feature = "quic-server"),
    target_arch = "wasm32"
))]
compile_error!(
    "the features `quic-client` and `quic-server` are for native targets; use `web` on wasm32"
);

mod chain;
pub mod codec;
pub mod control;
mod error;
pub mod frame;
#[cfg(feature = "log")]
pub mod log;
mod pending;
pub mod publisher;
pub mod quic;
pub mod subscriber;
#[cfg(feature = "log")]
mod unpack;
pub mod varint;
#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub mod web;

#[cfg(test)]
mod proofs;

pub use chain::{HASH_TICKS, SYNC_TICKS};
pub use codec::{Codec, Delta, Step};
pub use control::ControlFrame;
pub use error::StreamError;
pub use frame::{
    Bundle, Change, Frame, FrameLimits, Origin, Sideband, Snapshot, SnapshotPair, TickSync,
};
#[cfg(feature = "log-write")]
pub use log::{LogConfig, LogWriter, Written};
#[cfg(feature = "log")]
pub use log::{LogEnds, LogError, LogEvent, LogReader, Progress, Trailer};
pub use publisher::{Listener, Packet, Publisher, PublisherConfig, Told};
pub use subscriber::{Action, Shown, Subscriber};
