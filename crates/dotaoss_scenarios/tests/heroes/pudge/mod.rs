//! Pudge (`npc_dota_hero_pudge`) Dota 7.42a comprehensive scenario suite.

use dotaoss_proto::Fixed;

mod dotaoss_only;
mod legacy_non_vscript;
mod meat_hook;
mod rot_dismember;
mod stats_flesh_heap;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
