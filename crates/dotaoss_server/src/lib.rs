//! Simulation and network server for DotaOSS.
//!
//! [`engine`] is how state is kept and walked and knows nothing of Dota;
//! [`game`] is the game itself and knows nothing about sockets. Everything a
//! participant is allowed to see leaves through `dotaoss_proto`; everything else,
//! including the randomness, stays here.

#![forbid(unsafe_code)]

pub mod chat;
pub mod engine;
// Temporary wire-compatibility shield for W2: `game/` is hashed into `RULES_IDENTITY` /
// `WIRE_FINGERPRINT` and contains two non-test `let _ =` discards (`area_scratch.rs:161`
// and `match_world.rs:389`). Remove once `BUILD_ID` flips in W3.
#[allow(clippy::let_underscore_must_use)]
pub mod game;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod game_loop;
pub mod lobby;
pub mod local;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod net;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod outside;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod pick_clock;
pub mod profile;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod replay;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod spectators;
