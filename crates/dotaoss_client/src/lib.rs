//! Fold a server stream into a [`ClientSession`] and issue orders against its current view.
//!
//! [`Seat`] handles the lobby and match start. A session can also use shared
//! team snapshots in process. [`ClientSession::seated`] checks an order
//! and records it when the caller accepts it for delivery.
//!
//! ```
//! use dotaoss_client::{ClientSession, IssuedOrder, SubmitError};
//! use dotaoss_proto::{Order, OutgoingOrder, Target};
//!
//! fn stop(session: &mut ClientSession, out: &mut Vec<OutgoingOrder>)
//!     -> Result<u32, SubmitError<()>> {
//!     let mut seat = session.seated().map_err(SubmitError::Issue)?;
//!     seat.issue(IssuedOrder::hero(Order::Move { target: Target::None }), |sent| {
//!         out.push(*sent);
//!         Ok(())
//!     })
//! }
//! ```
//!
//! Enable `transport` for native TCP, `websocket` for native WebSockets or
//! `web` for the browser's WebSocket.

#![forbid(unsafe_code)]

use dotaoss_core::roshan_data;

mod direction_stability;
pub use direction_stability::{DIRECTION_HISTORY_CAPACITY, DirectionHistory};
mod ability_read;
pub mod bot_actions;
pub mod candidate_table;
#[cfg(feature = "ui")]
mod catalog;
pub mod chat;
#[cfg(feature = "ui")]
mod commands;
#[cfg(feature = "transport")]
mod connection;
pub mod courier;
#[cfg(feature = "ui")]
pub mod hero_demo;
#[cfg(feature = "transport")]
use dotaoss_wire::inbox;
#[cfg(feature = "ui")]
pub mod interp;
mod lair;
pub mod lanes;
mod lasthit;
#[cfg(feature = "transport")]
use dotaoss_wire::latency;
mod session_bounds;
use session_bounds as limits;
mod lobby;
mod match_static;
mod observer;
pub mod order_legality;
mod orders;
#[cfg(feature = "transport")]
use dotaoss_wire::ping;
#[cfg(feature = "transport")]
mod play;
#[cfg(feature = "transport")]
use dotaoss_wire::receipts;
#[cfg(all(feature = "transport", not(target_arch = "wasm32")))]
use dotaoss_wire::redial;
mod seat;
pub mod select;
mod session;
pub mod shop;
pub mod tactics;
mod tree_query;
mod unit_queries;
pub mod unit_state;
#[cfg(all(feature = "transport", not(target_arch = "wasm32")))]
use connection::socket;
pub use tree_query::TreeQuery;
pub use unit_queries::*;
#[cfg(feature = "transport")]
mod source;
#[cfg(feature = "transport")]
use dotaoss_wire::transport;
#[cfg(feature = "ui")]
pub mod ui;
pub use ability_read::*;
pub use chat::*;
pub use dotaoss_replay::project::project_view_for_team;
#[cfg(feature = "replay")]
pub use dotaoss_replay::reader::{
    MAX_REPLAY_FILE_BYTES, MAX_REPLAY_WINDOW, ReplayPlayer, ReplayStatus,
};
pub use dotaoss_replay::unit_definition;
pub use lair::*;
pub use lasthit::*;
pub use limits::*;
pub use lobby::*;
pub use match_static::*;
pub use observer::*;
pub use orders::*;
pub use seat::*;
pub use session::*;
pub use shop::*;
/// Sight over a live or replay session's ground and forest.
pub type SightGround = dotaoss_replay::sight::SightGround<MatchStatic>;

#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub use dotaoss_wire::WebSocketLink;
#[cfg(feature = "ui")]
pub use {catalog::*, commands::*, ui::*};
#[cfg(feature = "transport")]
pub use {
    connection::lobby::{LobbyEvent, join_seat, wait_for_start},
    connection::{
        catalogue, catalogue_after, greet, greet_on, greet_on_with_version, join, join_on,
        join_on_with_version,
    },
    inbox::{Inbox, InboxOverflow},
    latency::*,
    ping::*,
    play::*,
    receipts::*,
    source::*,
    transport::*,
};
#[cfg(all(feature = "transport", not(target_arch = "wasm32")))]
pub use {dotaoss_wire::monotonic_clock, redial::Redial, socket::*};
