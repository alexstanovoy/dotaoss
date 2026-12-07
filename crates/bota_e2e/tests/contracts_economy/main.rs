//! Unified protocol-only E2E test suite for Shard s10:
//! Client/replay parity, economy/buyback/bounty/death-cost/recap/kill-credit,
//! view contracts, core 7.42a mechanics, and hero/item 7.42a parity.

#![allow(clippy::too_many_lines, clippy::float_arithmetic)]

mod client_replay_parity;
mod economy_bounty_credit;
mod economy_buyback;
mod economy_death_cost_recap;
mod parity_742a_group_a;
mod parity_742a_group_b1;
mod parity_742a_group_b2;
mod parity_742a_group_c;
mod parity_742a_support;
mod parity_core_economy_combat;
mod parity_core_objectives_creeps;
mod parity_core_pathing_vision;
mod parity_core_shop_courier;
mod view_contract_privacy;
mod view_contract_units;
mod view_contract_world;
