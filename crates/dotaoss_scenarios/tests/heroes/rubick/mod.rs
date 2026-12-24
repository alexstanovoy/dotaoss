//! Rubick (`npc_dota_hero_rubick`) Dota 7.42a comprehensive scenario suite.

use dotaoss_proto::Fixed;

mod dotaoss_only;
mod legacy_non_vscript;
mod spell_steal;
mod stats_curiosity;
mod telekinesis_fade_bolt;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
