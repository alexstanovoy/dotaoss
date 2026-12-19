//! Wire WorldView contracts, ClientSession/replay parity, and client-vs-server order legality.

#![cfg_attr(test, allow(clippy::unwrap_used))]
#![allow(clippy::too_many_lines, clippy::float_arithmetic)]

mod client_and_replay_parity;
mod order_legality;
mod view_privacy;
mod view_units;
mod view_world;
