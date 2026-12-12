//! Everything a bota client needs that is not drawing.
//!
//! A bot is one call: [`Link::play`] connects, takes a seat and plays the
//! match to its end, asking a closure for orders once per tick. The parts it
//! is made of stand on their own: [`join`] takes a seat over any
//! [`Transport`], [`play`] drives a joined seat, a [`Seat`] turns the lobby
//! and the match start into a [`ClientSession`], and the session is the
//! client's picture of the match, folded from the server's messages, which
//! numbers the orders given and tracks what stands after the server's
//! answers.
//!
//! ```no_run
//! use bota_client_core::{IssuedOrder, Link, PlayError};
//! use bota_core::fountain_pos;
//! use bota_proto::{HeroId, Order, Target};
//!
//! fn main() -> Result<(), PlayError> {
//!     let outcome = Link::play("127.0.0.1:4455", "bot", HeroId::SHADOW_FIEND, |session| {
//!         let enemy = fountain_pos(session.map(), session.enemy());
//!         Some(IssuedOrder::hero(Order::Attack { target: Target::Pos(enemy) }))
//!     })?;
//!     println!("winner: {:?}", outcome.winner);
//!     Ok(())
//! }
//! ```
//!
//! The socket transports speak TCP (`host:port`, the default) and, with the
//! `websocket` feature, `ws://` and `wss://` (see [`Endpoint`]); one binary
//! WebSocket message carries one frame. They are left out for `wasm32`, where
//! the embedder supplies a [`Transport`] of its own, or with the `web` feature
//! the browser's WebSocket as a `LiveLink` (`WebSocketLink`).
//!
//! The `transport` feature adds a polling match source, and `replay` adds
//! streaming replay playback. Snapshot interpolation is available in [`interp`].
//! The `ui` feature also adds app state, input handling, and derived facts for rendering.
//!
//! A client can project a spectator snapshot onto a team's view with the default features. A
//! replay's side facts for the snapshot's tick (the `SideFacts` record that stands before it) are
//! passed along; a snapshot with none takes `None`.
//! ```
//! use bota_client_core::project_view_for_team;
//! use bota_proto::{Team, WorldView};
//!
//! fn radiant_view(snapshot: &WorldView) -> WorldView {
//!     project_view_for_team(snapshot, Team::Radiant, None)
//! }
//! ```

#![forbid(unsafe_code)]

use bota_core::roshan_data;

mod direction_stability;
pub use direction_stability::{DIRECTION_HISTORY_CAPACITY, DirectionHistory};
mod ability_read;
pub mod bot_actions;
pub mod candidate_table;
mod catalog;
mod chat;
mod commands;
mod connection;
pub mod courier;
mod handshake;
pub mod hero_demo;
#[cfg(feature = "transport")]
use bota_wire::inbox;
pub mod interp;
mod item_merge;
mod lair;
pub mod lanes;
mod lasthit;
use bota_wire::latency;
mod session_bounds;
use session_bounds as limits;
mod match_static;
mod observer;
pub mod order_legality;
mod orders;
#[cfg(any(feature = "transport", not(target_arch = "wasm32")))]
use bota_wire::ping;
mod play;
mod readiness;
#[cfg(any(feature = "transport", not(target_arch = "wasm32")))]
use bota_wire::receipts;
#[cfg(not(target_arch = "wasm32"))]
use bota_wire::redial;
#[cfg(all(feature = "replay", feature = "transport"))]
mod replay;
mod seat;
mod session;
pub mod shop;
pub mod tactics;
mod tree_query;
mod unit_queries;
pub mod unit_state;
#[cfg(not(target_arch = "wasm32"))]
use connection::socket;
pub use tree_query::TreeQuery;
pub use unit_queries::*;
#[cfg(feature = "transport")]
mod source;
mod timer_journal;
use bota_wire::transport;
#[cfg(feature = "ui")]
pub mod ui;
pub use ability_read::*;
pub use bota_replay::project::project_view_for_team;
#[cfg(feature = "replay")]
pub use bota_replay::reader::{
    MAX_REPLAY_FILE_BYTES, MAX_REPLAY_WINDOW, ReplayPlayer, ReplayStatus,
};
pub use bota_replay::unit_definition;
pub use catalog::*;
pub use chat::*;
pub use commands::*;
pub use connection::lobby::{LobbyEvent, LobbyTiming, join_seat, wait_for_start};
pub use connection::{
    catalogue, catalogue_after, greet, greet_on, greet_on_with_version, join, join_on,
    join_on_with_version,
};
pub use handshake::*;
#[cfg(feature = "transport")]
pub use inbox::{Inbox, InboxOverflow};
pub use lair::*;
pub use lasthit::*;
pub use latency::*;
pub use limits::*;
pub use match_static::*;
pub use observer::*;
pub use orders::*;
#[cfg(any(feature = "transport", not(target_arch = "wasm32")))]
pub use ping::*;
pub use play::*;
pub use readiness::*;
#[cfg(any(feature = "transport", not(target_arch = "wasm32")))]
pub use receipts::*;
#[cfg(not(target_arch = "wasm32"))]
pub use redial::Redial;
pub use seat::*;
pub use session::*;
pub use shop::*;
/// Sight over a live or replay session's ground and forest.
pub type SightGround = bota_replay::sight::SightGround<MatchStatic>;
#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub use bota_wire::WebSocketLink;
#[cfg(not(target_arch = "wasm32"))]
pub use bota_wire::monotonic_clock;
#[cfg(not(target_arch = "wasm32"))]
pub use socket::*;
#[cfg(feature = "transport")]
pub use source::*;
pub use timer_journal::*;
pub use transport::*;
#[cfg(feature = "ui")]
pub use ui::*;
