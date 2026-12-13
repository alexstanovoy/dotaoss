//! What a forced or self movement declares besides its path: the states it holds its unit in,
//! where it sets the unit down and what becomes of the unit's orders.
//!
//! Dota moves a unit with a motion controller (`modifier_knockback` and the abilities' own
//! controllers). Every one of them lets its unit pass through other bodies, and only those that
//! ask for it (`should_stun`) stun it. Where it ends, `FindClearSpaceForUnit` puts the unit on the
//! nearest ground its hull fits.

use dotaoss_proto::{AbilityId, ForcedPhase, Vec2};

use crate::{State, forced_movement_bounds, rules};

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

/// How many rings of GridNav cells round the aimed one a clear-space search looks through: as far
/// as a scroll's landing search reaches, so that no landing finds ground a teleport could not.
pub const CLEAR_SPACE_RINGS: i32 = rules::SCROLL_LANDING_RINGS;
const _: () = assert!(rules::SCROLL_LANDING_STEP == rules::GRID_CELL_SIZE);

/// The spots a clear-space search tries, in order, when the hull does not fit at `aim`: the
/// centres of the GridNav cells, ring by ring round the cell `aim` lies in, the cell itself
/// first (Dota puts a hero aimed at (8000, 5000) beside a cliff on (8032, 5024), the centre of
/// that cell). Within a ring the nearer centre to `aim` comes first, and a tie goes to the lower
/// row, then the lower column, so the order never depends on the ground.
pub fn clear_space_candidates(aim: Vec2) -> impl Iterator<Item = Vec2> {
    let cell = |v: dotaoss_proto::Fixed| v.to_int().div_euclid(rules::GRID_CELL_SIZE);
    let (column, row) = (cell(aim.x), cell(aim.y));
    (0..=CLEAR_SPACE_RINGS).flat_map(move |ring| {
        let mut centres: Vec<(i64, i32, i32, Vec2)> = (-ring..=ring)
            .flat_map(|dy| (-ring..=ring).map(move |dx| (dx, dy)))
            .filter(|&(dx, dy)| dx.abs().max(dy.abs()) == ring)
            .map(|(dx, dy)| {
                let centre = Vec2::from_ints(
                    (column + dx) * rules::GRID_CELL_SIZE + rules::GRID_CELL_SIZE / 2,
                    (row + dy) * rules::GRID_CELL_SIZE + rules::GRID_CELL_SIZE / 2,
                );
                (centre.distance_squared(aim), dy, dx, centre)
            })
            .collect();
        centres.sort_unstable_by_key(|&(near, dy, dx, _)| (near, dy, dx));
        centres.into_iter().map(|(_, _, _, centre)| centre)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clear_space_search_starts_at_the_centre_of_the_aimed_cell() {
        let mut spots = clear_space_candidates(Vec2::from_ints(8000, 5000));
        assert_eq!(spots.next(), Some(Vec2::from_ints(8032, 5024)));
        // The first ring: the nearer centres to the aim first, (7968, 5024) before (8096, 5024).
        assert_eq!(spots.next(), Some(Vec2::from_ints(7968, 5024)));
    }

    #[test]
    fn every_ring_of_a_clear_space_search_is_whole_and_in_order() {
        let aim = Vec2::from_ints(8250, 5000);
        let spots: Vec<Vec2> = clear_space_candidates(aim).collect();
        let rings = CLEAR_SPACE_RINGS as usize;
        assert_eq!(spots.len(), (2 * rings + 1) * (2 * rings + 1));
        assert_eq!(spots[0], Vec2::from_ints(8224, 5024));
        for ring in 1..=rings {
            let (first, last) = ((2 * ring - 1).pow(2), (2 * ring + 1).pow(2));
            assert!(
                spots[first..last]
                    .windows(2)
                    .all(|pair| pair[0].distance_squared(aim) <= pair[1].distance_squared(aim)),
                "ring {ring}"
            );
        }
    }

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
