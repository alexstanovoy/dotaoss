//! Wire WorldView contracts, ClientSession/replay parity, and client-vs-server order legality.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]
#![allow(clippy::too_many_lines, clippy::float_arithmetic)]

mod client_and_replay_parity;
mod order_legality;
mod twin_worlds;
mod view_privacy;
mod view_units;
mod view_world;
mod what_events_tell;
mod what_units_tell;
