//! Where a body is set down when the spot it is sent to does not take it: the order in which
//! Dota's `FindClearSpaceForUnit` tries the ground around (Dota 7.42a, build 7029: 1,500 aims
//! beside trees, cliffs, the fountain and other bodies).
//!
//! The spot itself comes first. Past it the search goes out ring by ring, a hull and
//! [`RING_MARGIN`] apart: the spots spaced evenly along the ring, then the centres of the
//! navigation cells the ring has just passed, which is how a body slips into a gap one cell
//! wide.

use dotaoss_proto::{Angle, Fixed, Vec2};

use crate::{clamp_to_map, point_ahead, rules};

/// World units a ring lies beyond the last, over the hull of the body set down.
const RING_MARGIN: i32 = 5;
/// The arc between two spots of a ring, in tenths of the hull of the body set down.
const SPOT_ARC_TENTHS: i64 = 26;
/// The least hull a search spaces its rings by, so that a body without one is searched for too.
const LEAST_HULL: i32 = 8;
/// How far out the search goes, in world units: as far as a scroll's search for open ground.
pub const CLEAR_SPACE_REACH: i32 = rules::SCROLL_LANDING_RINGS * rules::SCROLL_LANDING_STEP;

/// Two pi in millionths.
const TURN_MICRO: i64 = 6_283_185;

/// How many spots a ring of `radius` world units has for a body of `hull`: as many arcs of
/// [`SPOT_ARC_TENTHS`] as fit whole.
const fn spots_on_ring(radius: i32, hull: i32) -> u32 {
    let spots = TURN_MICRO * radius as i64 * 10 / (SPOT_ARC_TENTHS * hull as i64 * 1_000_000);
    if spots < 1 { 1 } else { spots as u32 }
}

/// The spots a body of `hull` (its bound radius) is tried on, in order, when it does not fit at
/// `aim`. Dota begins each ring at a spot of its own choosing; here a ring begins east of the aim
/// and goes round against the clock, so that the same ground always gives the same landing.
pub fn clear_space_candidates(aim: Vec2, hull: Fixed) -> impl Iterator<Item = Vec2> {
    let hull = hull.to_int().max(LEAST_HULL);
    let step = hull + RING_MARGIN;
    (1..=CLEAR_SPACE_REACH / step).flat_map(move |ring| {
        let radius = ring * step;
        ring_spots(aim, radius, spots_on_ring(radius, hull)).chain(cell_centres_between(
            aim,
            radius - step,
            radius,
        ))
    })
}

fn ring_spots(aim: Vec2, radius: i32, spots: u32) -> impl Iterator<Item = Vec2> {
    (0..spots).map(move |at| {
        let brads = (at * (1 << 16) / spots) as u16;
        clamp_to_map(point_ahead(aim, Angle { brads }, rules::units(radius)))
    })
}

/// The centres of the navigation cells further than `inner` from `aim` and no further than
/// `outer`, by row from the south and by column from the west.
fn cell_centres_between(aim: Vec2, inner: i32, outer: i32) -> impl Iterator<Item = Vec2> {
    let cell = rules::GRID_CELL_SIZE;
    let cells = move |along: Fixed| {
        (along.to_int() - outer - cell).div_euclid(cell)..=(along.to_int() + outer).div_euclid(cell)
    };
    let (inner, outer) = (rules::units(inner), rules::units(outer));
    cells(aim.y).flat_map(move |row| {
        cells(aim.x).filter_map(move |column| {
            let centre = Vec2::from_ints(column * cell + cell / 2, row * cell + cell / 2);
            (centre.within(aim, outer)
                && !centre.within(aim, inner)
                && centre == clamp_to_map(centre))
            .then_some(centre)
        })
    })
}

/// Whether a body of `hull` at `at` stands clear of a closed navigation cell. Dota tests the
/// square about the body rather than its circle, and one that only touches the cell is in it. The
/// cells go on past every border of the map, below zero in the south and west.
pub fn hull_clears_cell(at: Vec2, hull: Fixed, cell: (i32, i32)) -> bool {
    let outside = |at: Fixed, cell: i32| {
        let low = i64::from(rules::GRID_CELL_SIZE) * i64::from(cell) * i64::from(Fixed::ONE.raw);
        let high = low + i64::from(rules::units(rules::GRID_CELL_SIZE).raw);
        let (at, hull) = (i64::from(at.raw), i64::from(hull.raw));
        at + hull < low || at - hull > high
    };
    outside(at.x, cell.0) || outside(at.y, cell.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERO: Fixed = Fixed::from_int(24);

    fn offsets(aim: Vec2, count: usize) -> Vec<(i32, i32)> {
        clear_space_candidates(aim, HERO)
            .take(count)
            .map(|at| {
                let rounded = |v: Fixed| (v + Fixed::from_ratio(1, 2)).to_int();
                (
                    rounded(at.x) - aim.x.to_int(),
                    rounded(at.y) - aim.y.to_int(),
                )
            })
            .collect()
    }

    #[test]
    fn a_hero_is_tried_29_units_out_then_58_as_dota_does() {
        // Half a cell off every centre near it, so that no centre comes in the first ring.
        let aim = Vec2::from_ints(6400, 6400);
        assert_eq!(
            offsets(aim, 7),
            [
                (29, 0),
                (-29, 0),
                (58, 0),
                (18, 55),
                (-47, 34),
                (-47, -34),
                (18, -55)
            ]
        );
    }

    #[test]
    fn rings_have_as_many_spots_as_dota_gives_them() {
        // Ring by ring as measured on build 7029.
        let measured = [
            (1, 2),
            (2, 5),
            (3, 8),
            (4, 11),
            (5, 14),
            (6, 17),
            (12, 35),
            (13, 37),
            (16, 46),
            (20, 58),
            (25, 73),
            (26, 75),
            (38, 110),
        ];
        for (ring, spots) in measured {
            assert_eq!(spots_on_ring(ring * 29, 24), spots, "ring {ring}");
        }
    }

    #[test]
    fn the_centre_of_the_aimed_cell_comes_after_the_first_ring_and_before_the_second() {
        // The Radiant fountain's scroll landing: 18 units off the centre of its cell.
        let aim = Vec2::from_ints(1968, 2327);
        let spots: Vec<Vec2> = clear_space_candidates(aim, HERO).take(4).collect();
        assert_eq!(spots[2], Vec2::from_ints(1952, 2336));
        assert_eq!(spots[3], Vec2::from_ints(1968 + 58, 2327));
    }

    #[test]
    fn every_candidate_lies_on_the_map_and_within_reach() {
        let farthest = rules::units(CLEAR_SPACE_REACH + 1);
        for aim in [Vec2::from_ints(3, 3), Vec2::from_ints(9000, 9000)] {
            for at in clear_space_candidates(aim, HERO) {
                assert_eq!(at, clamp_to_map(at));
                assert!(at.within(aim, farthest), "{at:?} from {aim:?}");
            }
        }
    }

    #[test]
    fn a_hull_clears_a_cell_by_its_square_and_not_by_touching() {
        let cell = (100, 100);
        let at = |x, y| Vec2::from_ints(6400 + x, 6400 + y);
        assert!(hull_clears_cell(at(-25, 32), HERO, cell));
        assert!(!hull_clears_cell(at(-24, 32), HERO, cell));
        assert!(!hull_clears_cell(at(64 + 24, 32), HERO, cell));
        assert!(hull_clears_cell(at(64 + 25, 32), HERO, cell));
        // Off the corner by less than the hull along both axes: the circle is clear, the square is not.
        assert!(!hull_clears_cell(at(-20, -20), HERO, cell));
    }
}
