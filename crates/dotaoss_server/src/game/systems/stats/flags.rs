//! The states a unit's modifiers hold it in, as its stat block keeps them: what hides, phases, banishes or
//! protects it.

use dotaoss_core::{Odds, State};

use crate::game::Stats;

use super::Sums;

/// Keeps on the stat block the states one modifier holds ([`dotaoss_core::ModifierKind::held_states`]).
pub(super) fn apply_states(now: &mut Stats, sums: &mut Sums, held: State) {
    now.phased |= held.contains(State::PHASED);
    now.invulnerable |= held.contains(State::INVULNERABLE);
    now.hides |= held.intersects(State::INVISIBLE.union(State::CONCEALED));
    now.hidden_body |= held.contains(State::HIDDEN_BODY);
    now.true_sight_immune |= held.contains(State::TRUESIGHT_IMMUNE);
    now.out_of_world |= held.contains(State::OUT_OF_GAME);
    now.flies |= held.contains(State::FLYING_MOVEMENT);
    now.flying_vision |= held.contains(State::FLYING_VISION);
    if held.contains(State::ETHEREAL) {
        sums.ethereal_pct.get_or_insert(0);
    }
}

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

/// What a modifier's flags do besides the states they hold ([`apply_states`]): walking through trees,
/// blinding, letting magic through, striking true, moving unobstructed and blocking heals.
pub(super) fn apply_presence_flags(
    now: &mut Stats,
    sums: &mut Sums,
    flags: dotaoss_core::ModFlags,
) {
    if flags == dotaoss_core::ModFlags::NONE {
        return;
    }
    now.tree_walking |= flags.has(dotaoss_core::ModFlags::TREE_WALKING);
    sums.zero_vision |= flags.has(dotaoss_core::ModFlags::ZERO_VISION);
    if flags.has(dotaoss_core::ModFlags::ETHEREAL) {
        sums.ethereal_pct = Some(sums.ethereal_pct.map_or(40, |had| had.max(40)));
    }
    if flags.has(dotaoss_core::ModFlags::TRUE_STRIKE) {
        now.accuracy = now.accuracy.or(Odds::percent(100));
    }
    if flags.has(dotaoss_core::ModFlags::FREE_PATHING) {
        now.unobstructed_movement = true;
        now.tree_walking = true;
    }
    if flags.has(dotaoss_core::ModFlags::DISABLE_HEALING) {
        sums.restoration_blocked = true;
    }
}
