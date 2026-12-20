#![expect(clippy::unwrap_used, reason = "integration test helpers")]

#[path = "../support/mod.rs"]
mod support;

mod action_phase_privacy;
mod activity_model;
mod activity_observation_gap;
mod activity_profiles;
mod additional_actions;
mod attack_once;
mod attack_timing_units;
mod bot_actions;
mod control_state;
mod minions;
mod order_legality;
mod owned_body_position;
mod queue_count;
mod selection;
