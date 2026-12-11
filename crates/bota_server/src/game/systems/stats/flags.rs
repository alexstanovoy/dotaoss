//! The status flags a modifier or an effect sets on a unit's stats: what hides, phases, banishes or protects it.

use bota_core::Odds;

use crate::game::Stats;

use super::Sums;

pub(super) fn hide_body(now: &mut Stats) {
    now.hidden_body = true;
    now.hides = true;
    now.true_sight_immune = true;
}

pub(super) fn banish_out_of_world(now: &mut Stats, phased: bool) {
    now.out_of_world = true;
    now.invulnerable = true;
    hide_body(now);
    now.phased |= phased;
}

pub(super) fn apply_presence_flags(now: &mut Stats, sums: &mut Sums, flags: bota_core::ModFlags) {
    if flags == bota_core::ModFlags::NONE {
        return;
    }
    now.tree_walking |= flags.has(bota_core::ModFlags::TREE_WALKING);
    now.phased |= flags.has(bota_core::ModFlags::PHASED);
    sums.zero_vision |= flags.has(bota_core::ModFlags::ZERO_VISION);
    now.invulnerable |= flags.has(bota_core::ModFlags::INVULNERABLE);
    if flags.has(bota_core::ModFlags::ETHEREAL) {
        sums.ethereal_pct = Some(sums.ethereal_pct.map_or(40, |had| had.max(40)));
    }
    now.hides |= flags.has(bota_core::ModFlags::INVISIBLE);
    now.true_sight_immune |= flags.has(bota_core::ModFlags::TRUE_SIGHT_IMMUNE);
    if flags.has(bota_core::ModFlags::TRUE_STRIKE) {
        now.accuracy = now.accuracy.or(Odds::percent(100));
    }
    now.flies |= flags.has(bota_core::ModFlags::FLIES);
    now.flying_vision |= flags.has(bota_core::ModFlags::FLYING_VISION);
    if flags.has(bota_core::ModFlags::FREE_PATHING) {
        now.unobstructed_movement = true;
        now.tree_walking = true;
        now.phased = true;
    }
    if flags.has(bota_core::ModFlags::OUT_OF_WORLD) {
        now.out_of_world = true;
        now.invulnerable = true;
        if !flags.has(bota_core::ModFlags::VISIBLE_OUT_OF_WORLD) {
            hide_body(now);
        }
        now.phased = true;
    }
    if flags.has(bota_core::ModFlags::DISABLE_HEALING) {
        sums.restoration_blocked = true;
    }
}
