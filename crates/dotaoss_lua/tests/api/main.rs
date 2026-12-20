#![expect(clippy::unwrap_used, reason = "integration test helpers")]

#[path = "../support/mod.rs"]
mod support;

mod ability_extras;
mod ability_metadata;
mod ability_state_queries;
mod active_ability_queries;
mod catalogue;
mod catalogue_queries;
mod chat_queries;
mod class_tables;
mod clock_queries;
mod core;
mod distance_queries;
mod dota_bugs;
mod game_state_stages;
mod identity;
mod match_metadata;
mod math_queries;
mod numeric;
mod owner_reads;
mod ping_queries;
mod player_queries;
mod queries;
mod reference_constants;
mod reference_gates;
mod undefined_api_reads;
mod unit_names;
