//! Unified protocol-only E2E test suite for client/replay parity,
//! economy/buyback/bounty/death-cost/recap/kill-credit, and view contracts.

#![allow(clippy::too_many_lines, clippy::float_arithmetic)]

mod client_replay_parity;
mod economy_bounty_credit;
mod economy_buyback;
mod economy_death_cost_recap;
mod view_contract_privacy;
mod view_contract_units;
mod view_contract_world;
