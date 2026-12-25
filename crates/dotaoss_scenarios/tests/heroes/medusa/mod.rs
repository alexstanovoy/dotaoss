//! Medusa (`npc_dota_hero_medusa`, Dota 7.42a build 7029) comprehensive oracle-clean E2E tests.

mod dotaoss_only;
mod grasp_and_gaze;
mod legacy_non_vscript;
mod split_and_snake;
mod stats_mana_shield;

use dotaoss_proto::Fixed;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
