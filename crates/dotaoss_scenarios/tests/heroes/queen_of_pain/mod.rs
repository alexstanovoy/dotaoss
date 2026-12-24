//! Comprehensive black-box behavioral suite for Queen of Pain (`npc_dota_hero_queenofpain`, build 7029).

use dotaoss_proto::Fixed;

mod dotaoss_only;
mod legacy_non_vscript;
mod scream_sonic_wave;
mod shadow_strike_blink;
mod stats_succubus;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
