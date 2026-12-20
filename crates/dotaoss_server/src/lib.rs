//! Simulation and network server for DotaOSS.
//!
//! Simulation logic lives in `dotaoss_world`; this crate wraps it with TCP/WebSocket
//! transport, replay recording, and match hosting.

#![forbid(unsafe_code)]

#[cfg(panic = "abort")]
compile_error!("per-match isolation requires panic = \"unwind\"");

pub use dotaoss_world::{MatchConfig, MatchSecrets, OrderDelay, chat, lobby, local, profile};
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod game_loop;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod net;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod outside;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod replay;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod spectators;
