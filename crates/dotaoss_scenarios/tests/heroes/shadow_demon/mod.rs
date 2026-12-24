//! Shadow Demon (`npc_dota_hero_shadow_demon`) Dota 7.42a comprehensive scenario suite.

use dotaoss_proto::Fixed;

mod disruption_disseminate;
mod dotaoss_only;
mod legacy_non_vscript;
mod poison_purge;
mod stats_menace;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
