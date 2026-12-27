//! Shared vocabulary and wire format for the DotaOSS game protocol.
//!
//! Everything `dotaoss_server` and `dotaoss_client_sdk` exchange is defined
//! here. A type belongs in this crate when it crosses the wire, or when it is
//! needed to read what crosses the wire. What the server promises about the
//! exchange beyond the types is the [`contract`].

#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::get_unwrap,
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::cast_possible_truncation,
    clippy::unchecked_time_subtraction,
    clippy::panic_in_result_fn,
    clippy::allow_attributes_without_reason,
    clippy::disallowed_methods
)]
#![cfg_attr(
    test,
    allow(
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::cast_possible_truncation,
        clippy::disallowed_methods,
        reason = "tests assert by panicking and exercise compatibility APIs",
    )
)]

pub mod ability_draft;
mod attrs;
mod bounded;
mod bounded_types;
mod chat;
mod codec;
pub mod contract;
mod entity_ids;
mod event;
mod fingerprint;
mod fixed_literal;
pub mod game_limits;
mod identity;
mod ids;
pub mod limits;
mod match_rule;
mod math;
mod msg;
mod order;
mod own;
mod peer;
mod preamble;
mod registry;
mod report;
mod status;
mod talents;
mod time;
mod unpack {
    use crate::{LEN_PREFIX, MAX_PAYLOAD_LEN};
    /// Most bytes one [`ServerMsg::Compressed`](crate::ServerMsg::Compressed) part may unpack to:
    /// `Deflater::pack` emits one frame-aligned compressed part per wire frame, each frame at most
    /// [`LEN_PREFIX`] + [`MAX_PAYLOAD_LEN`] bytes. A part that unpacks to more is a bomb, and the
    /// stream is refused.
    pub const MAX_UNPACKED_PART_LEN: usize = LEN_PREFIX + MAX_PAYLOAD_LEN;
}
mod view;

#[cfg(test)]
mod proofs;
#[cfg(test)]
mod tests;

pub use ability_draft::*;
pub use attrs::*;
pub use bounded::seat_name as deserialize_seat_name;
pub use bounded::seq as deserialize_bounded_seq;
pub use bounded_types::*;
pub use chat::*;
pub use codec::*;
pub use event::*;
pub use fingerprint::*;
pub use fixed_literal::*;
pub use game_limits::*;
pub use identity::{SeatIdentity, valid_version};
pub use ids::*;
pub use limits::{
    MAX_ANNOUNCED_NAME_BYTES, MAX_CHAT_BYTES, MAX_CHAT_GRAPHEMES, MAX_CLIENT_PAYLOAD_LEN,
    MAX_DECODED_BYTES, MAX_EVENTS_PER_BATCH, MAX_PAYLOAD_LEN, MAX_SHOWN_NAME_BYTES,
    MAX_VERSION_LEN,
};
pub use match_rule::*;
pub use math::*;
pub use msg::*;
pub use order::*;
pub use own::{LaterFactAudience, recyclable_buffer};
pub use peer::*;
pub use preamble::*;
pub use registry::*;
pub use report::*;
pub use status::*;
pub use talents::*;
pub use time::*;
pub use unpack::*;
pub use view::*;

/// Application close code of a game WebSocket whose transport stopped answering.
pub const WEBSOCKET_IDLE_CLOSE: u16 = 4001;
