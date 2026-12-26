//! Sight lines over the 64-unit cells, as Dota's own fog grid has them.
//!
//! A cell stops a viewer's line when its ground is higher than the viewer's,
//! when a fog blocker wall crosses it, or when a standing tree covers it and
//! the viewer stands no more than [`rules::TREE_SIGHT_TIERS_ABOVE`] above the
//! tree. Everything here is computed from what a match publishes: the
//! terrain, the fog blocker cells and the standing trees.

use std::sync::Arc;

use dotaoss_proto::{Angle, EffectId, Fixed, StatusFlags, Team, UnitView, Vec2};

use crate::{CellGrid, MapDef, PitZone, UnitIdentity, rules};

/// The forward sector of a directional source of ordinary sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SightCone {
    facing: Angle,
    half_width: u16,
}

impl SightCone {
    pub fn from_effects(
        facing: Angle,
        mut effects: impl Iterator<Item = EffectId>,
    ) -> Option<Self> {
        use crate::heroes::sniper::data::SNIPER_TAKE_AIM;
        let degrees = SNIPER_TAKE_AIM.value("view_restrict").ints::<1>()[0] as u32;
        effects
            .any(|effect| effect == EffectId::TAKE_AIM_BONUS)
            .then_some(Self {
                facing,
                half_width: ((degrees * 65536).div_ceil(720)) as u16,
            })
    }

    pub fn from_unit(unit: &UnitView) -> Option<Self> {
        Self::from_effects(unit.facing, unit.effects.iter().map(|effect| effect.id))
    }

    pub fn permits(cone: Option<Self>, from: Vec2, at: Vec2) -> bool {
        cone.is_none_or(|cone| {
            from == at
                || crate::facing_gap(cone.facing, crate::facing_towards(from, at))
                    <= cone.half_width
        })
    }
}

/// An ordinary or granted source of vision over world positions.
#[derive(Clone, Copy)]
pub struct PointSight {
    pub pos: Vec2,
    pub radius: Fixed,
    pub tier: u8,
    pub flying: bool,
}

impl PointSight {
    /// The unit's own sight and any sight it grants a side, such as a lit Watcher.
    pub fn from_unit(
        unit: &UnitView,
        map: &MapDef,
        tier: u8,
    ) -> impl Iterator<Item = (Team, Self)> {
        let pit_blind = crate::unit_definition(
            map,
            UnitIdentity {
                kind: unit.kind,
                hero: unit.hero,
                neutral: unit.neutral_creep,
                team: unit.team,
                pos: unit.pos,
            },
        )
        .is_some_and(|def| def.pit_blind);
        let eye = Self {
            pos: unit.pos,
            radius: Fixed::ZERO,
            tier,
            flying: false,
        };
        [
            unit.vision_radius().map(|radius| {
                (
                    unit.team,
                    Self {
                        radius: crate::pit_vision(radius, pit_blind, unit.pos, map.boss_zones),
                        flying: unit.statuses.bits & StatusFlags::FLYING_VISION != 0,
                        ..eye
                    },
                )
            }),
            unit.vision_grant
                .map(|(side, radius)| (side, Self { radius, ..eye })),
        ]
        .into_iter()
        .flatten()
        .filter(|(_, eye)| eye.radius > Fixed::ZERO)
    }

    #[inline]
    pub fn sees(self, at: Vec2, tier: u8, pits: &[PitZone], forest: &SightBlock) -> bool {
        at.within(self.pos, self.radius)
            && forest.spot_clear(self.pos, self.tier, self.flying, at, tier, pits)
    }
}

/// The nearest point of a circular effect to a viewer within reach of it. Callers
/// check the resulting sight line against that viewer's terrain and obstructions.
#[inline]
pub fn circle_sight_probe(from: Vec2, reach: Fixed, center: Vec2, radius: i32) -> Option<Vec2> {
    if reach <= Fixed::ZERO {
        return None;
    }
    if radius <= 0 {
        return from.within(center, reach).then_some(center);
    }

    let extra = i128::from(radius) << Fixed::FRAC_BITS;
    let limit = i128::from(reach.raw) + extra;
    let dx = i128::from(from.x.raw) - i128::from(center.x.raw);
    let dy = i128::from(from.y.raw) - i128::from(center.y.raw);
    let distance_squared = dx * dx + dy * dy;
    if distance_squared > limit * limit {
        return None;
    }
    Some(if distance_squared <= extra * extra {
        from
    } else {
        crate::movement::offset_along(center, dx, dy, distance_squared.isqrt(), extra)
    })
}

/// What stops a ground sight line, cell by cell.
///
/// Each cell holds the lowest tier a viewer must stand on for a line to
/// cross it: its ground's own tier, two above a tree covering it, or never
/// for a wall. Laid once over the terrain, then again about each tree that
/// comes or goes; read on every line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SightBlock {
    /// One byte per cell, row-major from the south-west corner.
    floor: Arc<Vec<u8>>,
}

/// The floor of a cell a fog blocker wall crosses: no viewer looks past it.
const WALL_FLOOR: u8 = u8::MAX;

/// Whether `to` lies in the near field of a viewer at `from`: in one of the cells within
/// [`rules::NEAR_SIGHT_CELLS_SQUARED`] of the viewer's cell, which it sees whatever their height.
/// The cells alone decide it, not where in them either stands.
#[inline]
pub fn in_near_field(from: Vec2, to: Vec2) -> bool {
    CellGrid::cell_of(from)
        .zip(CellGrid::cell_of(to))
        .is_some_and(|(from, to)| cells_apart_squared(from, to) <= rules::NEAR_SIGHT_CELLS_SQUARED)
}

#[inline]
fn cells_apart_squared(one: (usize, usize), other: (usize, usize)) -> i64 {
    let across = one.0.abs_diff(other.0) as i64;
    let along = one.1.abs_diff(other.1) as i64;
    across * across + along * along
}

/// Whether a viewer standing on `viewer_tier` may see ground of `target_tier` at `to`, the line
/// between them aside: ground no higher than its own, or any in its near field ([`in_near_field`]).
#[inline]
pub fn height_permits_sight(from: Vec2, viewer_tier: u8, to: Vec2, target_tier: u8) -> bool {
    target_tier <= viewer_tier || in_near_field(from, to)
}

impl SightBlock {
    /// Whether terrain and pit boundaries permit sight to reach the spot itself.
    #[inline]
    pub fn spot_clear(
        &self,
        from: Vec2,
        viewer_tier: u8,
        flying: bool,
        to: Vec2,
        target_tier: u8,
        pits: &[PitZone],
    ) -> bool {
        (flying || height_permits_sight(from, viewer_tier, to, target_tier))
            && crate::pit_sight_clear(pits, from, to)
            && (flying || self.clear(from, viewer_tier, to))
    }

    /// The ground alone, with no wall and no tree: `tier_at` is the
    /// elevation tier under a position.
    pub fn of_ground(tier_at: &impl Fn(Vec2) -> u8) -> SightBlock {
        let mut floor = vec![0; rules::GRID_CELLS * rules::GRID_CELLS];
        for cy in 0..rules::GRID_CELLS {
            for cx in 0..rules::GRID_CELLS {
                floor[cy * rules::GRID_CELLS + cx] = tier_at(CellGrid::cell_center((cx, cy)));
            }
        }
        SightBlock {
            floor: Arc::new(floor),
        }
    }

    /// Whether both values share the same immutable floor.
    pub fn same_layout(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.floor, &other.floor)
    }

    /// The ground and the closed cells of `walls`, with no tree standing:
    /// what [`SightBlock::with_trees`] raises a forest over. It never changes
    /// through a match, so it is laid once.
    pub fn of_terrain(tier_at: &impl Fn(Vec2) -> u8, walls: &CellGrid) -> SightBlock {
        let mut block = SightBlock::of_ground(tier_at);
        let floor = Arc::get_mut(&mut block.floor).expect("new sight floor is unshared");
        for cy in 0..rules::GRID_CELLS {
            for cx in 0..rules::GRID_CELLS {
                if !walls.cell_open(cx, cy) {
                    Self::raise(floor, (cx, cy), WALL_FLOOR);
                }
            }
        }
        block
    }

    /// The ground, the closed cells of `walls`, the map's own trees in
    /// `rooted` and the trees items put up in `planted`.
    ///
    /// A map tree covers every cell whose centre lies within
    /// `TREE_SIGHT_RADIUS_SQUARED` of it: the 2x2 cells of the square it
    /// stands on, so a row of trees two cells apart is a closed wall. A
    /// planted tree, smaller, covers the one cell it stands in.
    pub fn lay(
        tier_at: &impl Fn(Vec2) -> u8,
        walls: &CellGrid,
        rooted: impl IntoIterator<Item = Vec2>,
        planted: impl IntoIterator<Item = Vec2>,
    ) -> SightBlock {
        SightBlock::of_terrain(tier_at, walls).with_trees(tier_at, rooted, planted)
    }

    /// This block, laid by [`SightBlock::of_terrain`], with a forest
    /// standing on it, as [`SightBlock::lay`] has it.
    pub fn with_trees(
        &self,
        tier_at: &impl Fn(Vec2) -> u8,
        rooted: impl IntoIterator<Item = Vec2>,
        planted: impl IntoIterator<Item = Vec2>,
    ) -> SightBlock {
        let mut floor = Vec::clone(&self.floor);
        raise_trees(&mut floor, tier_at, rooted, planted);
        SightBlock {
            floor: Arc::new(floor),
        }
    }

    /// Lays afresh only the cells about trees that came or went: every cell
    /// a tree of `changed_rooted` or `changed_planted` covers goes back to
    /// the floor of `terrain` and is raised by the trees standing now.
    ///
    /// The result is the block [`SightBlock::with_trees`] lays over
    /// `terrain` for the forest as it now stands, as long as this block is
    /// `terrain` with the forest as it stood before, and `rooted` and
    /// `planted` hold every tree now standing within
    /// [`TREE_SIGHT_SHARE_REACH`] of a changed one (any more are harmless).
    /// A cell no changed tree covers keeps its floor: it is raised again
    /// only by trees that stood before too, which raised it already.
    pub fn relay_trees(
        &mut self,
        terrain: &SightBlock,
        tier_at: &impl Fn(Vec2) -> u8,
        (changed_rooted, changed_planted): (&[Vec2], &[Vec2]),
        rooted: impl IntoIterator<Item = Vec2>,
        planted: impl IntoIterator<Item = Vec2>,
    ) {
        let floor = Arc::make_mut(&mut self.floor);
        let changed_cells = changed_rooted.iter().flat_map(|&at| tree_cells(at)).chain(
            changed_planted
                .iter()
                .filter_map(|&at| CellGrid::cell_of(at)),
        );
        for (cx, cy) in changed_cells {
            let index = cy * rules::GRID_CELLS + cx;
            floor[index] = terrain.floor[index];
        }
        raise_trees(floor, tier_at, rooted, planted);
    }

    fn raise(floor: &mut [u8], cell: (usize, usize), height: u8) {
        let slot = &mut floor[cell.1 * rules::GRID_CELLS + cell.0];
        *slot = (*slot).max(height);
    }

    /// Whether a cell holds a fog blocker wall that stops even near sight.
    #[inline]
    pub fn is_wall(&self, cell: (usize, usize)) -> bool {
        CellGrid::index(cell.0, cell.1).is_none_or(|idx| self.floor[idx] == WALL_FLOOR)
    }

    /// Whether a cell stops the line of a viewer standing on `viewer_tier`.
    #[inline]
    pub fn stops(&self, cell: (usize, usize), viewer_tier: u8) -> bool {
        CellGrid::index(cell.0, cell.1)
            .is_none_or(|idx| self.floor[idx] == WALL_FLOOR || self.floor[idx] > viewer_tier)
    }

    /// Whether the ground sight line from a viewer on `viewer_tier` to a
    /// point crosses no cell that stops it.
    ///
    /// The line visits every cell it passes through, and slips between two
    /// cells that only touch at a corner it runs through exactly. The
    /// viewer's own cell and the target's never stop it, and neither do trees
    /// or ground rises within [`rules::NEAR_SIGHT_CELLS_SQUARED`] of the
    /// viewer's cell (Dota shows a unit its closest tiles even from inside a
    /// forest), while fog blocker walls always stop the line.
    #[inline]
    pub fn clear(&self, from: Vec2, viewer_tier: u8, to: Vec2) -> bool {
        let (Some(start), Some(end)) = (CellGrid::cell_of(from), CellGrid::cell_of(to)) else {
            return false;
        };
        let cells_x = end.0.abs_diff(start.0) as i64;
        let cells_y = end.1.abs_diff(start.1) as i64;
        if cells_x + cells_y <= 1 {
            return true;
        }
        // Near-sight pierces trees and terrain elevation, but never hard FoW blocker walls.
        let limit = if cells_apart_squared(start, end) <= rules::NEAR_SIGHT_CELLS_SQUARED {
            WALL_FLOOR - 1
        } else {
            viewer_tier
        };
        let x = Axis::of(from.x, to.x, start.0);
        let y = Axis::of(from.y, to.y, start.1);
        // A border is crossed at `left / run` of the way along the line;
        // both axes' times share the denominator `run_x * run_y`, with a
        // run of zero, never crossing, counted as one.
        let (scale_x, scale_y) = (y.run.max(1), x.run.max(1));
        let mut time_x = x.first_time(scale_x);
        let mut time_y = y.first_time(scale_y);
        let (step_x, step_y) = (x.cell * scale_x, y.cell * scale_y);
        let end_time = scale_x * scale_y;
        let mut cell = (start.0 as i64, start.1 as i64);
        for _ in 0..cells_x + cells_y {
            let next = time_x.min(time_y);
            if next >= end_time {
                break;
            }
            if time_x == next {
                cell.0 += x.step;
                time_x += step_x;
            }
            if time_y == next {
                cell.1 += y.step;
                time_y += step_y;
            }
            let at = (cell.0 as usize, cell.1 as usize);
            if at == end {
                break;
            }
            if self.stops(at, limit) {
                return false;
            }
        }
        true
    }
}

/// How far apart, along either axis, two trees can stand and still cover
/// one cell between them: trees farther apart never share a cell, so
/// felling or growing one changes nothing a tree beyond this decides.
pub const TREE_SIGHT_SHARE_REACH: i32 = 3 * rules::GRID_CELL_SIZE;

// Two trees covering one cell stand within twice the reach of a map tree's
// cover of each other, and a planted tree covers less than a map tree.
const _: () =
    assert!((TREE_SIGHT_SHARE_REACH as i64).pow(2) >= 4 * rules::TREE_SIGHT_RADIUS_SQUARED);
const _: () =
    assert!(2 * (rules::GRID_CELL_SIZE as i64 / 2).pow(2) <= rules::TREE_SIGHT_RADIUS_SQUARED);

/// Raises the cells every tree covers to what stops a line at it: two tiers
/// above the ground the tree stands on.
fn raise_trees(
    floor: &mut [u8],
    tier_at: &impl Fn(Vec2) -> u8,
    rooted: impl IntoIterator<Item = Vec2>,
    planted: impl IntoIterator<Item = Vec2>,
) {
    for at in rooted {
        let height = tier_at(at) + rules::TREE_SIGHT_TIERS_ABOVE + 1;
        for cell in tree_cells(at) {
            SightBlock::raise(floor, cell, height);
        }
    }
    for at in planted {
        if let Some(cell) = CellGrid::cell_of(at) {
            SightBlock::raise(floor, cell, tier_at(at) + rules::TREE_SIGHT_TIERS_ABOVE + 1);
        }
    }
}

/// Every cell a map tree standing at `at` covers: each whose centre lies
/// within the tree blocker radius of it. A side sees the tree when it sees
/// one of them.
pub fn tree_cells(at: Vec2) -> impl Iterator<Item = (usize, usize)> {
    let reach = Fixed::from_int(rules::GRID_CELL_SIZE * 2).raw;
    let low = CellGrid::cell_of(Vec2 {
        x: Fixed {
            raw: at.x.raw.saturating_sub(reach).max(0),
        },
        y: Fixed {
            raw: at.y.raw.saturating_sub(reach).max(0),
        },
    });
    let (x0, y0) = low.unwrap_or((rules::GRID_CELLS, rules::GRID_CELLS));
    let x1 = (x0 + 4).min(rules::GRID_CELLS - 1);
    let y1 = (y0 + 4).min(rules::GRID_CELLS - 1);
    let unit = i64::from(Fixed::ONE.raw);
    let radius_squared = rules::TREE_SIGHT_RADIUS_SQUARED * unit * unit;
    (y0..=y1)
        .flat_map(move |cy| (x0..=x1).map(move |cx| (cx, cy)))
        .filter(move |cell| CellGrid::cell_center(*cell).distance_squared(at) <= radius_squared)
}

/// One axis of a sight line walked cell by cell, in raw fixed units.
struct Axis {
    /// The cell index change at each border, `-1` or `1`.
    step: i64,
    /// How far the line runs along this axis in all.
    run: i64,
    /// How far from its start the line meets the first border ahead.
    left: i64,
    /// How far apart two borders are: one cell.
    cell: i64,
}

impl Axis {
    /// The axis of a line from `from` to `to` that starts in cell `start`.
    #[inline]
    fn of(from: Fixed, to: Fixed, start: usize) -> Axis {
        let cell = i64::from(rules::GRID_CELL_SIZE) * i64::from(Fixed::ONE.raw);
        let low = start as i64 * cell;
        let run = i64::from(to.raw) - i64::from(from.raw);
        let left = if run < 0 {
            i64::from(from.raw) - low
        } else {
            low + cell - i64::from(from.raw)
        };
        let step = if run < 0 { -1 } else { 1 };
        Axis {
            step,
            run: run.abs(),
            left,
            cell,
        }
    }

    /// When the first border is crossed, over the shared denominator; never
    /// for an axis the line does not run along.
    #[inline]
    fn first_time(&self, scale: i64) -> i64 {
        if self.run == 0 {
            i64::MAX
        } else {
            self.left * scale
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circle_sight_handles_combined_reach_beyond_fixed_range() {
        let viewer = Vec2::from_ints(-20_000, 0);
        let center = Vec2::from_ints(20_000, 0);
        assert_eq!(
            circle_sight_probe(viewer, Fixed::from_int(20_000), center, 20_000),
            Some(Vec2::ZERO),
        );
    }

    #[test]
    fn circle_sight_handles_radius_beyond_fixed_range() {
        let viewer = Vec2::from_ints(-30_000, 0);
        let center = Vec2::from_ints(30_000, 0);
        assert_eq!(
            circle_sight_probe(viewer, Fixed::from_int(10_000), center, 50_000),
            Some(Vec2::from_ints(-20_000, 0)),
        );
    }

    /// A ground with three tiers in bands and a few walls, so that tree
    /// heights and wall floors differ from cell to cell.
    fn tier_at(at: Vec2) -> u8 {
        (at.x.to_int() / 1500 % 3) as u8
    }

    fn walls() -> CellGrid {
        let mut walls = CellGrid::open();
        for cy in 100..110 {
            walls.close_cell(140, cy);
        }
        walls
    }

    /// A small deterministic generator: the same trees on every run.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self, below: i32) -> i32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 33) % below as u64) as i32
        }
    }

    /// Trees clustered about the wall and the tier borders, often a cell or
    /// less apart, some on the map's very edge.
    fn forest(lcg: &mut Lcg, count: usize) -> Vec<Vec2> {
        let clusters = [(8960, 6600), (1500, 3000), (0, 9000), (18432, 18432)];
        (0..count)
            .map(|i| {
                let (x, y) = clusters[i % clusters.len()];
                let mut at = |c: i32| (c + lcg.next(400) - 200).clamp(0, rules::MAP_SIZE);
                Vec2::from_ints(at(x), at(y))
            })
            .collect()
    }

    #[test]
    fn relaying_changed_trees_matches_laying_the_whole_forest_again() {
        let walls = walls();
        let terrain = SightBlock::of_terrain(&tier_at, &walls);
        let mut lcg = Lcg(7);
        let spots = forest(&mut lcg, 160);
        let mut rooted = vec![true; spots.len()];
        let mut planted: Vec<Vec2> = forest(&mut lcg, 12);
        let standing = |rooted: &[bool]| -> Vec<Vec2> {
            spots
                .iter()
                .zip(rooted)
                .filter_map(|(at, stands)| stands.then_some(*at))
                .collect()
        };
        let mut block = terrain.with_trees(&tier_at, standing(&rooted), planted.clone());
        for round in 0..200 {
            let mut changed_rooted = Vec::new();
            for _ in 0..1 + lcg.next(6) {
                let index = lcg.next(spots.len() as i32) as usize;
                rooted[index] = !rooted[index];
                changed_rooted.push(spots[index]);
            }
            let mut changed_planted = Vec::new();
            if round % 3 == 0 {
                let at = forest(&mut lcg, 1)[0];
                planted.push(at);
                changed_planted.push(at);
            } else if round % 3 == 1 && !planted.is_empty() {
                changed_planted.push(planted.remove(lcg.next(planted.len() as i32) as usize));
            }
            // Only the trees the contract asks for: those near a change.
            let reach = Fixed::from_int(TREE_SIGHT_SHARE_REACH).raw;
            let near = |at: &Vec2| {
                changed_rooted
                    .iter()
                    .chain(&changed_planted)
                    .any(|changed| {
                        (changed.x.raw - at.x.raw).abs() <= reach
                            && (changed.y.raw - at.y.raw).abs() <= reach
                    })
            };
            let near_rooted = standing(&rooted).into_iter().filter(near);
            let near_planted = planted.iter().copied().filter(near);
            block.relay_trees(
                &terrain,
                &tier_at,
                (&changed_rooted, &changed_planted),
                near_rooted.collect::<Vec<_>>(),
                near_planted.collect::<Vec<_>>(),
            );
            let laid = SightBlock::lay(&tier_at, &walls, standing(&rooted), planted.clone());
            assert_eq!(block, laid, "round {round}");
        }
    }

    #[test]
    fn felling_one_of_two_overlapping_trees_keeps_the_shared_cells_closed() {
        let terrain = SightBlock::of_terrain(&tier_at, &CellGrid::open());
        let (left, right) = (Vec2::from_ints(640, 640), Vec2::from_ints(704, 640));
        let shared = tree_cells(left)
            .find(|cell| tree_cells(right).any(|other| other == *cell))
            .expect("trees a cell apart share cells");
        let mut block = terrain.with_trees(&tier_at, [left, right], []);
        block.relay_trees(&terrain, &tier_at, (&[left], &[]), [right], []);
        assert!(block.stops(shared, 0));
        assert_eq!(block, terrain.with_trees(&tier_at, [right], []));
    }

    #[test]
    fn a_planted_tree_on_a_wall_leaves_the_wall_closed_when_it_goes() {
        let walls = walls();
        let terrain = SightBlock::of_terrain(&tier_at, &walls);
        let at = CellGrid::cell_center((140, 105));
        let mut block = terrain.with_trees(&tier_at, [], [at]);
        block.relay_trees(&terrain, &tier_at, (&[], &[at]), [], []);
        assert!(block.stops((140, 105), u8::MAX - 1));
        assert_eq!(block, terrain);
    }

    #[test]
    fn relaying_a_shared_block_leaves_the_other_holder_unchanged() {
        let terrain = SightBlock::of_terrain(&tier_at, &CellGrid::open());
        let at = Vec2::from_ints(640, 640);
        let mut block = terrain.with_trees(&tier_at, [at], []);
        let held = block.clone();
        block.relay_trees(&terrain, &tier_at, (&[at], &[]), [], []);
        assert!(!held.same_layout(&block), "a holder must see a new layout");
        assert_eq!(held, terrain.with_trees(&tier_at, [at], []));
    }

    #[test]
    fn the_near_field_shows_higher_ground_by_cells_and_no_further() {
        // One step up from column 100 on.
        let tier = |at: Vec2| u8::from(at.x >= Fixed::from_int(100 * rules::GRID_CELL_SIZE));
        let sight = SightBlock::of_ground(&tier);
        let sees = |from: (usize, usize), to: (usize, usize)| {
            let (from, to) = (CellGrid::cell_center(from), CellGrid::cell_center(to));
            sight.spot_clear(from, tier(from), false, to, tier(to), &[])
        };
        for lit in [(100, 50), (100, 52), (101, 50), (101, 51), (101, 49)] {
            assert!(sees((99, 50), lit), "{lit:?} is within the near field");
        }
        for dark in [(101, 52), (102, 50), (100, 53)] {
            assert!(!sees((99, 50), dark), "{dark:?} is beyond the near field");
        }
        // Where in its cell the viewer stands changes nothing.
        let corner = Vec2::from_ints(99 * 64, 50 * 64);
        assert!(in_near_field(corner, CellGrid::cell_center((101, 51))));
        assert!(!in_near_field(corner, CellGrid::cell_center((102, 50))));
        // Down from the high ground the whole slope is seen.
        assert!(sees((102, 50), (97, 50)));
    }

    #[test]
    fn near_sight_does_not_pierce_fog_blocker_walls() {
        let walls = walls();
        let flat = |_: Vec2| 1u8;
        let terrain = SightBlock::of_terrain(&flat, &walls);
        // Wall stands at x = 140, y in 100..110. (139, 105) -> (141, 105) is 2 cells apart
        // (dx^2 + dy^2 = 4 <= NEAR_SIGHT_CELLS_SQUARED = 5) and crosses the wall at (140, 105).
        let left = CellGrid::cell_center((139, 105));
        let right = CellGrid::cell_center((141, 105));
        assert!(
            !terrain.clear(left, 1, right),
            "near sight must not pierce a fog blocker wall"
        );
        // Diagonal 2-cell sight line across the wall (dx=2, dy=1 -> dist^2 = 5 <= 5).
        let diag = CellGrid::cell_center((141, 106));
        assert!(
            !terrain.clear(left, 1, diag),
            "diagonal near sight must not pierce a fog blocker wall"
        );
        // By contrast, a tree within near-sight range still allows seeing the adjacent tile past it.
        let tree_at = CellGrid::cell_center((100, 105));
        let with_tree = terrain.with_trees(&flat, [], [tree_at]);
        assert!(
            with_tree.clear(
                CellGrid::cell_center((99, 105)),
                1,
                CellGrid::cell_center((101, 105))
            ),
            "near sight still sees past a planted tree within near-sight range"
        );
    }
}
