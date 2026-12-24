//! Comprehensive black-box behavioral suite for Kez (`npc_dota_hero_kez`, build 7029).

use dotaoss_proto::Fixed;

mod dotaoss_only;
mod katana_abilities;
mod legacy_non_vscript;
mod sai_abilities;
mod stats_switch;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
