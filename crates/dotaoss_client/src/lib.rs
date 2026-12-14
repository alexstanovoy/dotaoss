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
//!     let seen = seat.latest();
//!     seat.issue(
//!         IssuedOrder::hero(Order::Move { target: Target::None }),
//!         seen,
//!         |sent| {
//!             out.push(*sent);
//!             Ok(())
//!         },
//!     )
//! }
//! ```
//!
//! Enable `transport` for native TCP, `websocket` for native WebSockets or
//! `web` for the browser's WebSocket.

#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable
)]

use dotaoss_core::roshan_data;

mod direction_stability;
pub use direction_stability::{DIRECTION_HISTORY_CAPACITY, DirectionHistory};
mod ability_read;
pub mod bot_actions;
pub mod candidate_table;
mod catalog;
pub mod chat;
mod commands;
#[cfg(any(feature = "transport", feature = "web"))]
mod connection;
pub mod courier;
pub mod hero_demo;
#[cfg(any(feature = "transport", feature = "web"))]
use dotaoss_wire::inbox;
pub mod interp;
mod lair;
pub mod lanes;
mod lasthit;
#[cfg(any(feature = "transport", feature = "web"))]
use dotaoss_wire::latency;
mod session_bounds;
use session_bounds as limits;
mod lobby;
mod match_static;
mod observer;
pub mod order_legality;
mod orders;
#[cfg(any(feature = "transport", feature = "web"))]
use dotaoss_wire::ping;
#[cfg(any(feature = "transport", feature = "web"))]
mod play;
#[cfg(any(feature = "transport", feature = "web"))]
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
#[cfg(any(feature = "transport", feature = "web"))]
mod source;
pub use ability_read::*;
pub use chat::*;
#[cfg(feature = "replay")]
pub use dotaoss_replay::project::project_view_for_team;
#[cfg(feature = "replay")]
pub use dotaoss_replay::reader::{
    MAX_REPLAY_FILE_BYTES, MAX_REPLAY_WINDOW, ReplayPlayer, ReplayStatus,
};
#[cfg(any(feature = "transport", feature = "web"))]
use dotaoss_wire::transport;
/// The catalogue body underlying a received unit, before temporary stat changes.
pub fn unit_definition(
    map: &dotaoss_core::MapDef,
    unit: &dotaoss_proto::UnitView,
) -> Option<&'static dotaoss_core::UnitDef> {
    dotaoss_core::unit_definition(
        map,
        dotaoss_core::UnitIdentity {
            kind: unit.kind,
            hero: unit.hero,
            neutral: unit.neutral_creep,
            team: unit.team,
            pos: unit.pos,
        },
    )
}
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
#[cfg(feature = "replay")]
pub type SightGround = dotaoss_replay::sight::SightGround<MatchStatic>;

#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub use connection::web::WebSocketLink;
pub use {catalog::*, commands::*};
#[cfg(any(feature = "transport", feature = "web"))]
pub use {
    connection::lobby::{LobbyEvent, join_seat, wait_for_start},
    connection::{greet, greet_with_agent, join, join_with_agent},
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
