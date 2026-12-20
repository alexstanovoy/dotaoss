#![expect(clippy::unwrap_used, reason = "integration test helpers")]

#[path = "../common/mod.rs"]
mod common;
#[macro_use]
#[path = "../wire/mod.rs"]
mod wire;

mod bad_links;
mod launcher;
mod replay_cap;
mod startup;
