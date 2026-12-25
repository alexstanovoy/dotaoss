//! Gold/XP economy: bounties, kill credit, buyback, net worth, death cost, recap, and passive gold/XP.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]
#![allow(clippy::too_many_lines, clippy::float_arithmetic)]

mod bounties_and_kill_credit;
mod buyback_and_net_worth;
mod death_cost_and_recap;
mod passive_gold_and_xp;
mod pregame_refund;
