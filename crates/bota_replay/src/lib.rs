//! What a match leaves to look back on, outside the wire.
//!
//! The replay is the build-locked recording of a match: only a build of its own wire plays it.
//! The match metadata file ([`meta`]) is its durable companion: a small log of facts (what each
//! seat held and had earned every game minute, the kills, the purchases, the levels, the
//! buildings that fell, the final items and the end) in a format of its own, which every later
//! build reads and which only grows. The [`Recorder`](meta::Recorder) writes it by watching the
//! records a replay holds, in the server while the match runs, or in any tool over a replay of
//! the same wire; the [`trailer`] carries it inside a replay without a record of its own.
//!
//! Enable `reader` for streaming playback, metadata recovery, and team perspective projection
//! on native and wasm32 targets. Enable `writer` to record replays on native targets.

#![forbid(unsafe_code)]

pub mod limits;
pub mod match_info;
pub mod meta;
#[cfg(feature = "reader")]
pub mod project;
#[cfg(feature = "reader")]
pub mod reader;
pub mod sight;
pub mod trailer;
mod unit_definition;
pub use unit_definition::unit_definition;
#[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
pub mod writer;

#[cfg(test)]
mod tests;
