#![expect(clippy::unwrap_used, reason = "integration test helpers")]

#[path = "../support/mod.rs"]
mod support;

mod buyback;
mod courier;
mod incoming_projectiles;
mod item_slot_queries;
mod modifier_queries;
mod observed_damage;
mod shared_unit_queries;
mod shop;
mod unit_lists;
mod unit_statistics;
mod upgrade_estimates;
