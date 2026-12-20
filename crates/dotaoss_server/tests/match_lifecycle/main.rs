#![expect(clippy::unwrap_used, reason = "integration test helpers")]

#[path = "../common/mod.rs"]
mod common;

mod cheats;
mod client;
mod departed_orders;
mod departed_watchers;
mod nxm;
mod permanent_leave;
mod practice_map;
mod seated_start;
mod solo;
mod team_leave;
mod time_limit;
mod victory;
