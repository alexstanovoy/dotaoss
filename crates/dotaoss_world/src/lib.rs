//! Deterministic 30 Hz simulation for DotaOSS.
//!
//! [`engine`] is how state is kept and walked and knows nothing of Dota;
//! [`game`] is the game itself and knows nothing about sockets or wall clocks.
//! Everything a participant is allowed to see leaves through `dotaoss_proto`;
//! everything else, including the randomness, stays here.

#![forbid(unsafe_code)]

pub mod chat;
pub mod engine;
pub mod game;
pub mod lobby;
pub mod local;
pub mod profile;
