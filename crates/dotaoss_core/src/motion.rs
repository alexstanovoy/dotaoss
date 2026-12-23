//! What a forced or self movement declares besides its path: the states it holds its unit in,
//! where it sets the unit down and what becomes of the unit's orders.
//!
//! Dota moves a unit with a motion controller (`modifier_knockback` and the abilities' own
//! controllers). Every one of them lets its unit pass through other bodies, and only those that
//! ask for it (`should_stun`) stun it. Where it ends, the unit is put on the nearest ground its
//! hull fits ([`clear_space_candidates`](crate::clear_space_candidates)).

use dotaoss_proto::{AbilityId, ForcedPhase};

use crate::{State, forced_movement_bounds};

/// What becomes of the moved unit's orders when a motion sets it down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OrderAfter {
    /// The unit goes on with what it was doing: a knockback leaves a walk or an attack standing.
    #[default]
    Keep,
    /// The unit stops, as Dota's `Stop()`: a return to a mark leaves it standing there.
    Stop,
}

/// The states a forced motion holds its unit in while it moves it, told as `phase` for `ability`
/// (the ability is `AbilityId(0)` for an item or a map rule).
///
/// Every motion phases its unit. It stuns only where [`forced_movement_bounds`] pins a stun:
/// that table is what every client accepts of a motion, so the two cannot disagree.
#[must_use]
pub fn forced_motion_states(view: Option<(AbilityId, ForcedPhase)>) -> State {
    let stuns = view.is_some_and(|(ability, phase)| {
        forced_movement_bounds(ability, phase, false).is_some_and(|bounds| bounds.needs_stun)
    });
    if stuns {
        State::PHASED | State::STUNNED
    } else {
        State::PHASED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_motion_stuns_only_where_the_client_bounds_pin_a_stun() {
        for pinned in [
            Some((AbilityId::MARCI_DISPOSE, ForcedPhase::Airborne)),
            Some((AbilityId::WALRUS_KICK, ForcedPhase::Airborne)),
        ] {
            assert_eq!(
                forced_motion_states(pinned),
                State::PHASED | State::STUNNED,
                "{pinned:?}"
            );
        }
        for free in [
            Some((AbilityId(0), ForcedPhase::Pushed)),
            Some((AbilityId::ELECTROMAGNETIC_REPULSION, ForcedPhase::Pushed)),
            Some((AbilityId::POUNCE, ForcedPhase::Airborne)),
            Some((AbilityId::FLAMEBREAK, ForcedPhase::Airborne)),
            Some((AbilityId::BUNNY_HOP, ForcedPhase::Airborne)),
            None,
        ] {
            assert_eq!(forced_motion_states(free), State::PHASED, "{free:?}");
        }
    }
}
