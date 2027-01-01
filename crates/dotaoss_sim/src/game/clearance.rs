//! The ground as a body meets it: closed terrain as squares, trees and
//! structures as circles, and at every node of the walking lattice how far
//! the nearest of them stands.

use std::sync::OnceLock;

use dotaoss_core::{
    CellGrid, isqrt64, point_box_distance_squared, rules, segment_box_distance_squared,
    segment_distance_below, segment_distance_squared,
};
use dotaoss_proto::{Fixed, Team, Vec2};

use crate::game::{bucket_coords, bucket_of};

const NODES: usize = rules::WALK_CELLS;
const NODE: i32 = rules::WALK_CELL_SIZE;
const CAP: i32 = rules::CLEARANCE_CAP;
const BUCKETS: usize = rules::BUCKETS;
/// Radius ceiling (in whole world units) for the bucket-indexed small circle class (trees).
const SMALL_CIRCLE_MAX: i32 = rules::TREE_RADIUS;

/// The static obstacles of a map and the room a body has anywhere on it.
///
/// Terrain closes whole cells, met as squares. A tree and a structure are
/// circles of their collision size, met exactly. At every node of the
/// walking lattice the room is the distance from the node's centre to the
/// nearest of them, capped at [`rules::CLEARANCE_CAP`]; zero on closed
/// ground.
#[derive(Clone, Debug)]
pub struct Clearance {
    /// The terrain, one bit per cell.
    terrain: CellGrid,
    /// The room at every node with only the terrain standing.
    terrain_room: Vec<u8>,
    /// The terrain plus standing tree GridNav cells (2x2 for map trees, 1x1 for planted trees).
    blocked: CellGrid,
    /// The room at every node with the terrain and standing trees.
    blocked_room: Vec<u8>,
    /// The room at every node with everything standing, row-major.
    room: Vec<u8>,
    /// The closed cells of `blocked`, and the cells that a circle may reach into.
    closed: CellBits,
    built: CellBits,
    /// Every circle, centre and radius, in sorted order.
    circles: Vec<(Vec2, Fixed)>,
    /// Where each bucket's small circles begin in `bucket_items`, one more entry
    /// than there are buckets.
    bucket_start: Vec<u32>,
    /// Indexes into `circles` for small circles (`radius <= SMALL_CIRCLE_MAX`),
    /// grouped by the bucket their centre falls in.
    bucket_items: Vec<u32>,
    /// Large circles (`radius > SMALL_CIRCLE_MAX`, structures) stored flat alongside
    /// their index in `circles`.
    large_circles: Vec<(Vec2, Fixed, u32)>,
    /// The widest circle's radius across both classes, in whole world units.
    widest: i32,
}

/// The base field of each map, with everything the map starts with
/// standing, laid once per process.
static BASES: [OnceLock<Clearance>; dotaoss_core::MAPS.len()] =
    [const { OnceLock::new() }; dotaoss_core::MAPS.len()];

impl Clearance {
    /// Open ground everywhere, with nothing standing on it.
    pub fn open() -> Clearance {
        Clearance::with_room(CellGrid::open(), vec![CAP as u8; NODES * NODES])
    }

    /// The field of a terrain with nothing standing on it.
    pub fn from_cells(terrain: CellGrid) -> Clearance {
        let terrain_room = terrain_room_of(&terrain);
        Clearance::with_room(terrain, terrain_room)
    }

    /// A terrain and the room it leaves, with nothing standing on it.
    fn with_room(terrain: CellGrid, terrain_room: Vec<u8>) -> Clearance {
        Clearance {
            closed: CellBits::closed_in(&terrain),
            built: CellBits::none(),
            blocked: terrain.clone(),
            blocked_room: terrain_room.clone(),
            terrain,
            room: terrain_room.clone(),
            terrain_room,
            circles: Vec::new(),
            bucket_start: vec![0; BUCKETS * BUCKETS + 1],
            bucket_items: Vec::new(),
            large_circles: Vec::new(),
            widest: 0,
        }
    }

    /// The field of a terrain with a set of circles standing on it.
    pub fn build(terrain: CellGrid, circles: Vec<(Vec2, Fixed)>) -> Clearance {
        let mut field = Clearance::from_cells(terrain);
        field.set_circles(circles);
        field
    }

    /// A map's field with everything it starts with standing: its terrain,
    /// its buildings and its forest.
    pub fn of_map(map: &'static dotaoss_core::MapDef) -> Clearance {
        BASES[map.index()]
            .get_or_init(|| {
                let terrain = terrain_cells(map);
                let terrain_room = terrain_room_of(&terrain);
                let mut blocked = terrain.clone();
                for at in crate::game::tree_positions(map, crate::game::terrain_of(map)) {
                    for (cx, cy) in dotaoss_core::tree_cells(at) {
                        blocked.close_cell(cx, cy);
                    }
                }
                let blocked_room = terrain_room_of(&blocked);
                let mut field = Clearance {
                    closed: CellBits::closed_in(&blocked),
                    built: CellBits::none(),
                    terrain,
                    terrain_room,
                    blocked,
                    room: blocked_room.clone(),
                    blocked_room,
                    circles: Vec::new(),
                    bucket_start: vec![0; BUCKETS * BUCKETS + 1],
                    bucket_items: Vec::new(),
                    large_circles: Vec::new(),
                    widest: 0,
                };
                field.set_circles(map_circles(map));
                field
            })
            .clone()
    }

    /// The same terrain and its precomputed room, with no circles standing on it.
    pub fn terrain_only(&self) -> Clearance {
        Clearance::with_room(self.terrain.clone(), self.terrain_room.clone())
    }

    /// The terrain alone.
    pub fn terrain(&self) -> &CellGrid {
        &self.terrain
    }

    /// Every circle standing, in sorted order.
    pub fn circles(&self) -> &[(Vec2, Fixed)] {
        &self.circles
    }

    /// Replaces the circles standing with a new set, redoing the room only
    /// about the circles that came or went.
    pub fn set_circles(&mut self, mut circles: Vec<(Vec2, Fixed)>) {
        circles.sort_unstable();
        circles.dedup();
        let (mut gone, mut came) = (Vec::new(), Vec::new());
        let (mut i, mut j) = (0, 0);
        loop {
            match (self.circles.get(i), circles.get(j)) {
                (Some(old), Some(new)) if old == new => {
                    i += 1;
                    j += 1;
                }
                (old, Some(new)) if old.is_none_or(|old| old > new) => {
                    came.push(*new);
                    j += 1;
                }
                (Some(old), _) => {
                    gone.push(*old);
                    i += 1;
                }
                (None, _) => break,
            }
        }
        self.circles = circles;
        self.index_circles();
        for &(at, radius) in &gone {
            let reach = radius.to_int() + CAP;
            let (lo, hi) = node_window(at, reach);
            self.recompute(lo, hi);
        }
        for &(at, radius) in &came {
            let (lo, hi) = node_window(at, radius.to_int() + CAP);
            splat(&mut self.room, at, radius, lo, hi);
        }
    }

    /// Lays the size-class circle indexes out afresh: small circles (`<= SMALL_CIRCLE_MAX`,
    /// trees) in the bucket grid and large circles (structures) in a flat vector.
    fn index_circles(&mut self) {
        let small_limit = Fixed::from_int(SMALL_CIRCLE_MAX).raw;
        self.widest = 0;
        self.built = CellBits::none();
        let mut counts = vec![0u32; BUCKETS * BUCKETS + 1];
        let mut large = Vec::new();
        let mut small_count = 0usize;
        for (index, &(at, radius)) in self.circles.iter().enumerate() {
            self.widest = self.widest.max(whole_units(radius));
            self.built.set_about(at, radius);
            if radius.raw <= small_limit {
                counts[bucket_of(at) + 1] += 1;
                small_count += 1;
            } else {
                large.push((at, radius, index as u32));
            }
        }
        for b in 1..counts.len() {
            counts[b] += counts[b - 1];
        }
        let mut fill = counts.clone();
        let mut items = vec![0u32; small_count];
        for (index, &(at, radius)) in self.circles.iter().enumerate() {
            if radius.raw <= small_limit {
                let b = bucket_of(at);
                items[fill[b] as usize] = index as u32;
                fill[b] += 1;
            }
        }
        self.bucket_start = counts;
        self.bucket_items = items;
        self.large_circles = large;
    }

    /// Replaces the trees standing on the terrain with full-footprint trees (2x2 GridNav
    /// cells, 128x128: rooted and Sprout/spell trees) and ironwood (1x1 GridNav cell, 64x64)
    /// footprints, redoing the room only about cells that opened or closed.
    pub fn set_trees(
        &mut self,
        rooted: impl IntoIterator<Item = Vec2>,
        planted: impl IntoIterator<Item = Vec2>,
    ) {
        let mut next = self.terrain.clone();
        for at in rooted {
            for (cx, cy) in dotaoss_core::tree_cells(at) {
                next.close_cell(cx, cy);
            }
        }
        for at in planted {
            if let Some((cx, cy)) = CellGrid::cell_of(at) {
                next.close_cell(cx, cy);
            }
        }
        let diff = self.blocked.diff_cells(&next);
        if diff.opened.is_empty() && diff.closed.is_empty() {
            return;
        }
        self.blocked = next;
        for (cx, cy) in diff.opened {
            self.closed.set((cx, cy), false);
            let (lo, hi) = cell_node_window(cx, cy);
            self.recompute_blocked(lo, hi);
            self.recompute(lo, hi);
        }
        for (cx, cy) in diff.closed {
            self.closed.set((cx, cy), true);
            let (lo, hi) = cell_node_window(cx, cy);
            splat_cell(&mut self.blocked_room, cx, cy, lo, hi);
            splat_cell(&mut self.room, cx, cy, lo, hi);
        }
    }

    /// Recomputes `blocked_room` from scratch for every node of a window.
    fn recompute_blocked(&mut self, lo: (usize, usize), hi: (usize, usize)) {
        let cells = rules::GRID_CELLS as i32;
        let span = CAP / rules::GRID_CELL_SIZE + 1;
        for ny in lo.1..=hi.1 {
            let py = ny as i32 * NODE;
            let own_y = py / rules::GRID_CELL_SIZE;
            let cy0 = (own_y - span).max(0);
            let cy1 = (own_y + span).min(cells - 1);
            for nx in lo.0..=hi.0 {
                let px = nx as i32 * NODE;
                let own_x = px / rules::GRID_CELL_SIZE;
                let cx0 = (own_x - span).max(0);
                let cx1 = (own_x + span).min(cells - 1);
                let base = u32::from(self.terrain_room[ny * NODES + nx]);
                let mut best = base * base;
                for cy in cy0..=cy1 {
                    let dy = span_gap(py, cy, cy);
                    let dy2 = dy * dy;
                    if dy2 >= best {
                        continue;
                    }
                    for cx in cx0..=cx1 {
                        if self.blocked.cell_open(cx as usize, cy as usize)
                            || !self.terrain.cell_open(cx as usize, cy as usize)
                        {
                            continue;
                        }
                        let dx = span_gap(px, cx, cx);
                        best = best.min(dx * dx + dy2);
                    }
                }
                self.blocked_room[ny * NODES + nx] =
                    isqrt64(i64::from(best)).min(i64::from(CAP)) as u8;
            }
        }
    }

    /// Works the room out again from scratch for every node of a window.
    fn recompute(&mut self, lo: (usize, usize), hi: (usize, usize)) {
        for ny in lo.1..=hi.1 {
            for nx in lo.0..=hi.0 {
                self.room[ny * NODES + nx] = self.blocked_room[ny * NODES + nx];
            }
        }
        let pad = rules::units(self.widest + CAP);
        let from = Clearance::node_center(lo) - Vec2 { x: pad, y: pad };
        let to = Clearance::node_center(hi) + Vec2 { x: pad, y: pad };
        let mut near = Vec::new();
        self.each_circle_in(from, to, |index| near.push(index));
        for index in near {
            let (at, radius) = self.circles[index];
            splat(&mut self.room, at, radius, lo, hi);
        }
    }

    /// Calls back with every circle whose centre lies in a box, by index
    /// into [`Clearance::circles`], across both size classes.
    fn each_circle_in(&self, lo: Vec2, hi: Vec2, mut each: impl FnMut(usize)) {
        for &(at, _, index) in &self.large_circles {
            if at.x >= lo.x && at.x <= hi.x && at.y >= lo.y && at.y <= hi.y {
                each(index as usize);
            }
        }
        if self.bucket_items.is_empty() {
            return;
        }
        let (bx0, by0) = bucket_coords(lo);
        let (bx1, by1) = bucket_coords(hi);
        for by in by0..=by1 {
            for bx in bx0..=bx1 {
                let b = by * BUCKETS + bx;
                let (start, end) = (self.bucket_start[b], self.bucket_start[b + 1]);
                for &index in &self.bucket_items[start as usize..end as usize] {
                    let (at, _) = self.circles[index as usize];
                    if at.x >= lo.x && at.x <= hi.x && at.y >= lo.y && at.y <= hi.y {
                        each(index as usize);
                    }
                }
            }
        }
    }

    /// The node a position falls into, if it is on the map: the one whose
    /// centre is nearest, a node's square reaching half a node about it.
    pub fn node_of(pos: Vec2) -> Option<(usize, usize)> {
        let on = |v: Fixed| v.raw >= 0 && v.to_int() < rules::MAP_SIZE;
        if !on(pos.x) || !on(pos.y) {
            return None;
        }
        let node = |v: Fixed| ((v.to_int() + NODE / 2) / NODE) as usize;
        Some((node(pos.x), node(pos.y)))
    }

    /// The centre of a node: a gridnav cell's centre, corner or the
    /// midpoint of its edge.
    pub fn node_center(node: (usize, usize)) -> Vec2 {
        Vec2::from_ints(node.0 as i32 * NODE, node.1 as i32 * NODE)
    }

    /// The room at a node's centre, in whole world units.
    pub fn room_at(&self, node: (usize, usize)) -> i32 {
        i32::from(self.room[node.1 * NODES + node.0])
    }

    /// Whether a body of a collision size may stand at a node's centre.
    pub fn fits(&self, node: (usize, usize), radius: Fixed) -> bool {
        self.room_at(node) >= whole_units(radius)
    }

    /// Whether a position is on the map and a body of a collision size may
    /// stand at its node's centre.
    pub fn fits_at(&self, pos: Vec2, radius: Fixed) -> bool {
        Clearance::node_of(pos).is_some_and(|node| self.fits(node, radius))
    }

    /// Whether a position is on the map and on open terrain.
    pub fn walkable(&self, pos: Vec2) -> bool {
        self.terrain.open_at(pos)
    }

    /// Whether a spot is open terrain outside every tree and circle: where a
    /// thing may be put down or come out.
    pub fn stands_clear(&self, pos: Vec2) -> bool {
        if !self.blocked.open_at(pos) {
            return false;
        }
        let pad = rules::units(self.widest);
        let mut clear = true;
        self.each_circle_in(
            pos - Vec2 { x: pad, y: pad },
            pos + Vec2 { x: pad, y: pad },
            |index| {
                let (at, radius) = self.circles[index];
                if pos.within(at, radius) {
                    clear = false;
                }
            },
        );
        clear
    }

    /// Whether a body of a collision size standing at a point is clear of
    /// every obstacle.
    pub fn point_clear(&self, at: Vec2, radius: Fixed) -> bool {
        self.segment_clear(at, at, radius, false)
    }

    /// Whether a body set down at a point fits there: the square of its hull `bound` on open
    /// cells alone ([`dotaoss_core::hull_clears_cell`]), of which there are none off the map, and
    /// its collision size `radius` clear of every structure.
    pub fn body_fits(&self, at: Vec2, bound: Fixed, radius: Fixed) -> bool {
        let Some((column, row)) = CellGrid::cell_of(at) else {
            return false;
        };
        let around = whole_units(bound) / rules::GRID_CELL_SIZE + 1;
        let near = |cell: usize| (-around..=around).map(move |step| cell as i32 + step);
        let on_open_ground = near(row).all(|row| {
            near(column).all(|column| {
                let on_the_map = usize::try_from(column).ok().zip(usize::try_from(row).ok());
                on_the_map.is_some_and(|(column, row)| self.blocked.cell_open(column, row))
                    || dotaoss_core::hull_clears_cell(at, bound, (column, row))
            })
        });
        if !on_open_ground {
            return false;
        }
        let pad = radius + rules::units(self.widest);
        let pad = Vec2 { x: pad, y: pad };
        let mut clear = true;
        self.each_circle_in(at - pad, at + pad, |index| {
            let (centre, theirs) = self.circles[index];
            clear &= !at.within(centre, theirs + radius);
        });
        clear
    }

    /// Whether a body of a collision size can walk the straight segment
    /// clear of every obstacle.
    ///
    /// A body already inside an obstacle may walk out of it: an obstacle
    /// it overlaps where it stands does not stop a step that ends no deeper
    /// in it.
    pub fn capsule_clear(&self, from: Vec2, to: Vec2, radius: Fixed) -> bool {
        self.segment_clear(from, to, radius, true)
    }

    /// Whether a body of a collision size keeps clear of every obstacle
    /// along a segment, with or without leave to walk out of one it is
    /// already inside.
    fn segment_clear(&self, from: Vec2, to: Vec2, radius: Fixed, escape: bool) -> bool {
        if Clearance::node_of(from).is_none() || Clearance::node_of(to).is_none() {
            return false;
        }
        let blocked = self.closed.any_along(from, to, radius, |cell| {
            cell_stops(cell, from, to, radius, escape)
        });
        !blocked
            && !(self.built.any_along(from, to, radius, |_| true)
                && self
                    .circles
                    .iter()
                    .any(|&(at, theirs)| circle_stops(at, theirs, from, to, radius, escape)))
    }
}

/// The movement capabilities needed to place a body before or after creation.
#[derive(Clone, Copy, Debug)]
pub struct LandingBody {
    pub team: Team,
    /// How near another body may come to it.
    pub radius: Fixed,
    /// Its hull: what closed ground must leave room for.
    pub bound: Fixed,
    pub pathing_flight: bool,
}

/// A bounded clear-space query can exhaust its candidates. Its fallback is
/// a map-bounded position, not a promise of obstacle clearance.
#[derive(Clone, Copy, Debug)]
pub struct LandingResolution {
    pub at: Vec2,
    pub cleared: bool,
}

impl LandingBody {
    pub fn of_def(def: &dotaoss_core::UnitDef, team: Team) -> Self {
        Self {
            team,
            radius: Fixed::from_int(def.collision),
            bound: Fixed::from_int(def.bound),
            pathing_flight: def.flies || def.pathing_flight,
        }
    }
}

/// Static obstacles for planning: the field, and any circles laid over it
/// for one plan only.
#[derive(Clone, Copy)]
pub struct Obstacles<'a> {
    /// The ground as it stands.
    pub field: &'a Clearance,
    /// Circles that stand only for this plan: bodies routed round as if
    /// they were structures.
    pub extra: &'a [(Vec2, Fixed)],
    /// Team-conditioned bodies belonging to the map.
    pub base_blockers: &'a [dotaoss_core::BaseBlockerDef],
    pub team: Team,
    /// Active Earthshaker Fissure walls blocking movement/pathing.
    pub fissures: &'a [crate::game::Fissure],
    /// Entity allowed to walk across its own Fissures (Aghanim's Shard free pathing).
    pub skip_fissure_of: Option<crate::game::Entity>,
}

#[derive(Clone, Copy, Default)]
pub struct PaddedCircle {
    at: Vec2,
    x_range: (i32, u32),
    y_range: (i32, u32),
    radius_squared: i64,
}

impl PaddedCircle {
    pub fn new(at: Vec2, radius: Fixed) -> Self {
        let Some(radius_squared) = radius.squared_radius_raw() else {
            // No squared distance can pass this limit, even at the centre.
            return Self {
                radius_squared: -1,
                ..Self::default()
            };
        };
        let reach = i64::from(radius.raw);
        let axis = |value: Fixed| {
            let raw = i64::from(value.raw);
            let lo = (raw - reach).max(i64::from(i32::MIN)) as i32;
            let hi = (raw + reach).min(i64::from(i32::MAX)) as i32;
            (lo, hi.abs_diff(lo))
        };
        Self {
            at,
            x_range: axis(at.x),
            y_range: axis(at.y),
            radius_squared,
        }
    }

    fn misses(&self, centre: Vec2) -> bool {
        // Unsigned deltas outside an inclusive range exceed its width.
        if (centre.x.raw.wrapping_sub(self.x_range.0) as u32) > self.x_range.1
            || (centre.y.raw.wrapping_sub(self.y_range.0) as u32) > self.y_range.1
        {
            return true;
        }
        let dx = i64::from(centre.x.raw) - i64::from(self.at.x.raw);
        let dy = i64::from(centre.y.raw) - i64::from(self.at.y.raw);
        // Both axes passed the bounds check, so each delta is at most i32::MAX in magnitude.
        dx * dx + dy * dy > self.radius_squared
    }
}

impl Obstacles<'_> {
    /// Whether a body of a collision size may stand at a node's centre.
    pub fn fits(&self, node: (usize, usize), radius: Fixed) -> bool {
        self.fits_with_padded(node, radius, &[])
    }

    /// The prepared circles cover the first entries of `extra`, in order.
    pub fn fits_with_padded(
        &self,
        node: (usize, usize),
        radius: Fixed,
        padded: &[PaddedCircle],
    ) -> bool {
        self.field.fits(node, radius) && {
            let centre = Clearance::node_center(node);
            padded.iter().all(|circle| circle.misses(centre))
                && self.extra[padded.len()..]
                    .iter()
                    .all(|&(at, theirs)| !centre.within(at, theirs + radius))
                && self.map_fits(centre, radius)
                && self.fissure_fits(centre, radius)
        }
    }

    /// Whether a body of a collision size can walk the straight segment.
    pub fn clear(&self, from: Vec2, to: Vec2, radius: Fixed) -> bool {
        self.map_clear(from, to, radius)
            && self.fissure_clear(from, to, radius)
            && self.field.capsule_clear(from, to, radius)
            && self
                .extra
                .iter()
                .all(|&(at, theirs)| !circle_stops(at, theirs, from, to, radius, true))
    }

    /// Whether a body may stand at `at` without overlapping any blocking Fissure wall.
    pub fn fissure_fits(&self, at: Vec2, radius: Fixed) -> bool {
        self.fissures.iter().all(|fissure| {
            self.skip_fissure_of == Some(fissure.caster)
                || segment_distance_squared(at, fissure.start, fissure.end)
                    >= (rules::units(fissure.wall_radius) + radius).squared_raw()
        })
    }

    /// Whether a continuous step `(from, to)` stays clear of every blocking Fissure wall.
    /// A body already inside a wall may escape outward on the same side without crossing it.
    pub fn fissure_clear(&self, from: Vec2, to: Vec2, radius: Fixed) -> bool {
        self.fissures.iter().all(|fissure| {
            if self.skip_fissure_of == Some(fissure.caster) {
                return true;
            }
            let need = (rules::units(fissure.wall_radius) + radius).squared_raw();
            let nearest = segment_segment_distance_squared(from, to, fissure.start, fissure.end);
            if nearest >= need {
                return true;
            }
            let at_from = segment_distance_squared(from, fissure.start, fissure.end);
            let at_to = segment_distance_squared(to, fissure.start, fissure.end);
            at_from < need && at_to > at_from && nearest >= at_from
        })
    }

    /// Whether a body may stand at a point among the team's map bodies.
    pub fn map_fits(&self, at: Vec2, radius: Fixed) -> bool {
        self.base_blockers
            .iter()
            .filter(|blocker| blocker.team != self.team)
            .all(|blocker| {
                !at.within(
                    blocker.at,
                    rules::units(dotaoss_core::BASE_BLOCKER_BOUND) + radius,
                ) || blocker
                    .bodies()
                    .all(|(centre, theirs)| !at.within(centre, theirs + radius))
            })
    }

    /// Whether the team's map bodies leave a continuous step clear. A body
    /// displaced inside one may escape, but may not approach its centre.
    pub fn map_clear(&self, from: Vec2, to: Vec2, radius: Fixed) -> bool {
        self.base_blockers
            .iter()
            .filter(|blocker| blocker.team != self.team)
            .all(|blocker| {
                let bound = rules::units(dotaoss_core::BASE_BLOCKER_BOUND) + radius;
                !segment_hits_circle(blocker.at, from, to, bound, false)
                    || blocker
                        .bodies()
                        .all(|(at, theirs)| !circle_stops(at, theirs, from, to, radius, true))
            })
    }
}

/// A cell is this many bits of a raw coordinate wide.
const CELL_SHIFT: u32 = Fixed::FRAC_BITS + rules::GRID_CELL_SIZE.ilog2();
const _: () = assert!(1 << CELL_SHIFT == (rules::GRID_CELL_SIZE as i64) << Fixed::FRAC_BITS);
const CELL_WORDS: usize = rules::GRID_CELLS.div_ceil(u64::BITS as usize);

/// A bit for each cell of the map, laid by rows and once more by columns, so that a straight way is asked about along
/// whichever it crosses fewer of.
#[derive(Clone, Debug)]
struct CellBits([Vec<[u64; CELL_WORDS]>; 2]);

impl CellBits {
    fn none() -> Self {
        Self([const { [0; CELL_WORDS] }; 2].map(|row| vec![row; rules::GRID_CELLS]))
    }

    fn closed_in(cells: &CellGrid) -> Self {
        let mut bits = Self::none();
        for cy in 0..rules::GRID_CELLS {
            for cx in 0..rules::GRID_CELLS {
                if !cells.cell_open(cx, cy) {
                    bits.set((cx, cy), true);
                }
            }
        }
        bits
    }

    fn set(&mut self, (cx, cy): (usize, usize), on: bool) {
        for (lines, line, at) in [(0, cy, cx), (1, cx, cy)] {
            let word = &mut self.0[lines][line][at / 64];
            *word = *word & !(1 << (at % 64)) | u64::from(on) << (at % 64);
        }
    }

    /// Sets every cell of the square about a circle; the cells at the map's edge stand for what lies past it, too.
    fn set_about(&mut self, at: Vec2, radius: Fixed) {
        let span = |middle: Fixed| {
            let (middle, reach) = (i64::from(middle.raw), i64::from(radius.raw));
            cell_at(middle - reach)..=cell_at(middle + reach)
        };
        for cy in span(at.y) {
            for cx in span(at.x) {
                self.set((cx, cy), true);
            }
        }
    }

    /// Whether a test holds for any cell set that a straight way comes within `reach` of, and for none that lies further
    /// off than that on either axis.
    fn any_along(
        &self,
        from: Vec2,
        to: Vec2,
        reach: Fixed,
        mut holds: impl FnMut((usize, usize)) -> bool,
    ) -> bool {
        let raw = |v: Vec2| (i64::from(v.x.raw), i64::from(v.y.raw));
        let ((ax, ay), (bx, by)) = (raw(from), raw(to));
        let steep = (by - ay).abs() > (bx - ax).abs();
        // Along the lines it runs by, then across them, from the lower line to the higher.
        let (a, b) = if steep {
            ((ay, ax), (by, bx))
        } else {
            ((ax, ay), (bx, by))
        };
        let (low, high) = if a.1 <= b.1 { (a, b) } else { (b, a) };
        let reach = i64::from(reach.raw);
        let (first_line, last_line) = (cell_at(low.1 - reach), cell_at(high.1 + reach));
        // How far along it goes for each step across, 16 bits after the point. Across the whole map it is rounded off by
        // less than a unit.
        let slope = ((high.0 - low.0) << 16) / (high.1 - low.1).max(1);
        let along = |across: i64| low.0 + ((slope * (across - low.1)) >> 16);
        let spare = i64::from(Fixed::ONE.raw);
        let lines = self.0[usize::from(steep)].iter().enumerate();
        for (line, words) in lines.take(last_line + 1).skip(first_line) {
            // The part of the way no further than the reach below and above the line.
            let below = ((line as i64) << CELL_SHIFT) - reach;
            let above = ((line as i64 + 1) << CELL_SHIFT) + reach;
            let enters = if below <= low.1 { low.0 } else { along(below) };
            let leaves = if above >= high.1 {
                high.0
            } else {
                along(above)
            };
            let first = cell_at(enters.min(leaves) - reach - spare);
            let last = cell_at(enters.max(leaves) + reach + spare);
            let words = words.iter().copied().enumerate();
            for (word, mut bits) in words.take(last / 64 + 1).skip(first / 64) {
                if word == first / 64 {
                    bits &= !0 << (first % 64);
                }
                if word == last / 64 {
                    bits &= !0 >> (63 - last % 64);
                }
                while bits != 0 {
                    let at = word * 64 + bits.trailing_zeros() as usize;
                    if holds(if steep { (line, at) } else { (at, line) }) {
                        return true;
                    }
                    bits &= bits - 1;
                }
            }
        }
        false
    }
}

/// The cell a raw coordinate falls into, the map's edge cells holding what lies past it.
fn cell_at(raw: i64) -> usize {
    (raw >> CELL_SHIFT).clamp(0, rules::GRID_CELLS as i64 - 1) as usize
}

/// Whether a closed cell stops a body of a collision size on a straight way, with or without leave to escape as
/// [`circle_stops`] gives it.
fn cell_stops((cx, cy): (usize, usize), from: Vec2, to: Vec2, radius: Fixed, escape: bool) -> bool {
    let corner = |cx: usize, cy: usize| {
        Vec2::from_ints(
            cx as i32 * rules::GRID_CELL_SIZE,
            cy as i32 * rules::GRID_CELL_SIZE,
        )
    };
    let (lo, hi) = (corner(cx, cy), corner(cx + 1, cy + 1));
    let mut limit = radius.squared_raw();
    if escape {
        limit = limit.min(point_box_distance_squared(from, lo, hi));
    }
    segment_box_distance_squared(from, to, lo, hi) < limit
}

/// Whether a circle stops a body of a collision size walking a segment.
///
/// With leave to escape, a body already inside the circle where it stands
/// is let out of it: the circle stops only a step that comes nearer its
/// centre somewhere along it than where the body stands.
pub fn circle_stops(
    at: Vec2,
    theirs: Fixed,
    from: Vec2,
    to: Vec2,
    radius: Fixed,
    escape: bool,
) -> bool {
    segment_hits_circle(at, from, to, theirs + radius, escape)
}

#[inline]
fn segment_hits_circle(at: Vec2, from: Vec2, to: Vec2, bound: Fixed, escape: bool) -> bool {
    let pad = i64::from(bound.raw).abs();
    let overlaps = |at: Fixed, from: Fixed, to: Fixed| {
        let at = i64::from(at.raw);
        at + pad > i64::from(from.raw.min(to.raw)) && at - pad < i64::from(from.raw.max(to.raw))
    };
    if !overlaps(at.x, from.x, to.x) || !overlaps(at.y, from.y, to.y) {
        return false;
    }
    let mut limit = bound.squared_raw();
    if escape {
        limit = limit.min(from.distance_squared(at));
    }
    segment_distance_below(at, from, to, limit)
}

/// Exact integer squared distance (in raw Fixed² units) between two 2D line segments `ab` and `cd`.
pub fn segment_segment_distance_squared(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> i64 {
    if segments_intersect(a, b, c, d) {
        return 0;
    }
    segment_distance_squared(a, c, d)
        .min(segment_distance_squared(b, c, d))
        .min(segment_distance_squared(c, a, b))
        .min(segment_distance_squared(d, a, b))
}

fn segments_intersect(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let orient = |p: Vec2, q: Vec2, r: Vec2| -> i8 {
        let val = i128::from(q.x.raw - p.x.raw) * i128::from(r.y.raw - p.y.raw)
            - i128::from(q.y.raw - p.y.raw) * i128::from(r.x.raw - p.x.raw);
        if val > 0 {
            1
        } else if val < 0 {
            -1
        } else {
            0
        }
    };
    let on_box = |p: Vec2, q: Vec2, r: Vec2| {
        q.x.raw >= p.x.raw.min(r.x.raw)
            && q.x.raw <= p.x.raw.max(r.x.raw)
            && q.y.raw >= p.y.raw.min(r.y.raw)
            && q.y.raw <= p.y.raw.max(r.y.raw)
    };
    let o1 = orient(a, b, c);
    let o2 = orient(a, b, d);
    let o3 = orient(c, d, a);
    let o4 = orient(c, d, b);
    (o1 != o2 && o3 != o4)
        || (o1 == 0 && on_box(a, c, b))
        || (o2 == 0 && on_box(a, d, b))
        || (o3 == 0 && on_box(c, a, d))
        || (o4 == 0 && on_box(c, b, d))
}

/// A radius in whole world units, rounded up.
fn whole_units(radius: Fixed) -> i32 {
    ((i64::from(radius.raw) + ((1 << Fixed::FRAC_BITS) - 1)) >> Fixed::FRAC_BITS) as i32
}

/// The nodes a square window about a position covers, clamped to the map.
fn node_window(at: Vec2, reach: i32) -> ((usize, usize), (usize, usize)) {
    let last = NODES as i32 - 1;
    let node = |v: i32| (v + NODE / 2).div_euclid(NODE).clamp(0, last);
    let x0 = node(at.x.to_int() - reach);
    let x1 = node(at.x.to_int() + reach);
    let y0 = node(at.y.to_int() - reach);
    let y1 = node(at.y.to_int() + reach);
    ((x0 as usize, y0 as usize), (x1 as usize, y1 as usize))
}

/// The nodes whose clearance can be affected by a GridNav cell `(cx, cy)`.
fn cell_node_window(cx: usize, cy: usize) -> ((usize, usize), (usize, usize)) {
    let last = NODES as i32 - 1;
    let cell = rules::GRID_CELL_SIZE;
    let x0 = ((cx as i32 * cell - CAP) / NODE).clamp(0, last) as usize;
    let x1 = (((cx as i32 + 1) * cell + CAP) / NODE).clamp(0, last) as usize;
    let y0 = ((cy as i32 * cell - CAP) / NODE).clamp(0, last) as usize;
    let y1 = (((cy as i32 + 1) * cell + CAP) / NODE).clamp(0, last) as usize;
    ((x0, y0), (x1, y1))
}

/// Lowers the room of every node of a window to its distance from a closed GridNav cell.
fn splat_cell(room: &mut [u8], cx: usize, cy: usize, lo: (usize, usize), hi: (usize, usize)) {
    let (cx, cy) = (cx as i32, cy as i32);
    for ny in lo.1..=hi.1 {
        let dy = span_gap(ny as i32 * NODE, cy, cy);
        let dy2 = dy * dy;
        for nx in lo.0..=hi.0 {
            let dx = span_gap(nx as i32 * NODE, cx, cx);
            let far = isqrt64(i64::from(dx * dx + dy2)).min(i64::from(CAP)) as u8;
            let slot = &mut room[ny * NODES + nx];
            *slot = (*slot).min(far);
        }
    }
}

/// Lowers the room of every node of a window to its distance from a circle.
fn splat(room: &mut [u8], at: Vec2, radius: Fixed, lo: (usize, usize), hi: (usize, usize)) {
    let theirs = i64::from(radius.to_int());
    let reach = rules::units(radius.to_int() + CAP).squared_raw();
    for ny in lo.1..=hi.1 {
        for nx in lo.0..=hi.0 {
            let centre = Clearance::node_center((nx, ny));
            let apart = centre.distance_squared(at);
            if apart >= reach {
                continue;
            }
            let far = ((isqrt64(apart) >> Fixed::FRAC_BITS) - theirs).max(0);
            let slot = &mut room[ny * NODES + nx];
            *slot = (*slot).min(far as u8);
        }
    }
}

/// How far a coordinate lies from a span of cells along one axis, the
/// span's own edges counted as in it, in whole units.
fn span_gap(at: i32, first: i32, last: i32) -> u32 {
    let cell = rules::GRID_CELL_SIZE;
    (cell * first - at).max(at - cell * (last + 1)).max(0) as u32
}

/// The room at every node with only a terrain standing: the distance from
/// each node's centre to the nearest closed cell, the map's edge counted as
/// closed, capped.
fn terrain_room_of(terrain: &CellGrid) -> Vec<u8> {
    let cells = rules::GRID_CELLS as i32;
    let cell_nodes = rules::GRID_CELL_SIZE / NODE;
    let closed = |cx: i32, cy: i32| !terrain.cell_open(cx as usize, cy as usize);
    // Along each row of cells: the squared gap from each node column to the
    // nearest closed cell in the row, the edge counted as closed just past
    // either end.
    let mut rows = vec![0u32; rules::GRID_CELLS * NODES];
    for cy in 0..cells {
        let row = &mut rows[cy as usize * NODES..][..NODES];
        let mut last = -1;
        for (nx, slot) in row.iter_mut().enumerate() {
            let cx = nx as i32 / cell_nodes;
            if cx < cells && closed(cx, cy) {
                last = cx;
            }
            let gap = span_gap(nx as i32 * NODE, last, last);
            *slot = gap * gap;
        }
        let mut next = cells;
        for (nx, slot) in row.iter_mut().enumerate().rev() {
            let cx = nx as i32 / cell_nodes + 1;
            if cx < cells && closed(cx, cy) {
                next = cx;
            }
            let gap = span_gap(nx as i32 * NODE, next, next);
            *slot = (*slot).min(gap * gap);
        }
    }
    // Down each column: the row gaps combined with the gap across rows.
    let span = CAP / rules::GRID_CELL_SIZE + 2;
    let mut room = vec![0u8; NODES * NODES];
    for ny in 0..NODES {
        let at = ny as i32 * NODE;
        let own = at / rules::GRID_CELL_SIZE;
        let edge = span_gap(at, -1, -1).min(span_gap(at, cells, cells));
        for nx in 0..NODES {
            let mut best = edge * edge;
            for cy in (own - span).max(0)..=(own + span).min(cells - 1) {
                let across = span_gap(at, cy, cy);
                best = best.min(rows[cy as usize * NODES + nx] + across * across);
            }
            room[ny * NODES + nx] = isqrt64(i64::from(best)).min(i64::from(CAP)) as u8;
        }
    }
    room
}

/// A map's terrain as cells.
fn terrain_cells(map: &dotaoss_core::MapDef) -> CellGrid {
    let ground = crate::game::Ground::of(crate::game::terrain_of(map));
    let mut cells = CellGrid::open();
    for cy in 0..rules::GRID_CELLS {
        for cx in 0..rules::GRID_CELLS {
            if !ground.cell_walkable(cx, cy) {
                cells.close_cell(cx, cy);
            }
        }
    }
    cells
}

/// Every circle a map starts with: its buildings, at their collision sizes.
fn map_circles(map: &dotaoss_core::MapDef) -> Vec<(Vec2, Fixed)> {
    let mut circles = Vec::new();
    for at in map.fountains {
        circles.push((at, rules::units(dotaoss_core::FOUNTAIN.collision)));
    }
    for (team, at) in [dotaoss_proto::Team::Radiant, dotaoss_proto::Team::Dire]
        .into_iter()
        .zip(map.ancients)
    {
        if let Some(at) = at {
            circles.push((at, rules::units(dotaoss_core::ancient_of(team).collision)));
        }
    }
    for &(_, _, at) in map.radiant_towers.iter().chain(map.dire_towers) {
        circles.push((at, rules::units(rules::TOWER_COLLISION)));
    }
    for &(_, _, at) in map.barracks[0].iter().chain(map.barracks[1]) {
        circles.push((at, rules::units(rules::RAX_COLLISION)));
    }
    for &at in map.fillers[0].iter().chain(map.fillers[1]) {
        circles.push((at, rules::units(rules::FILLER_COLLISION)));
    }
    circles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepared_circle_matches_exact_distance_at_wire_extremes() {
        let point = |x, y| Vec2 {
            x: Fixed { raw: x },
            y: Fixed { raw: y },
        };
        let coordinates = [i32::MIN, -1, 0, 1, i32::MAX];
        for x in coordinates {
            for y in coordinates {
                let at = point(x, y);
                for raw in coordinates {
                    let radius = Fixed { raw };
                    let circle = PaddedCircle::new(at, radius);
                    for other_x in coordinates {
                        for other_y in coordinates {
                            let other = point(other_x, other_y);
                            assert_eq!(circle.misses(other), !other.within(at, radius));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_body_fits_as_near_to_one_border_of_the_map_as_to_any_other() {
        let field = Clearance::open();
        let (hull, middle) = (rules::units(24), rules::MAP_SIZE / 2);
        for (off, fits) in [(10, false), (24, false), (25, true)] {
            let far = rules::MAP_SIZE - off;
            for at in [(off, middle), (far, middle), (middle, off), (middle, far)] {
                let at = Vec2::from_ints(at.0, at.1);
                assert_eq!(field.body_fits(at, hull, hull), fits, "{at:?}");
            }
        }
    }

    #[test]
    fn size_class_clearance_matches_brute_force_across_all_maps() {
        let mut seed = 0x517c_c1b7_2722_0a95_u64;
        let mut draw = |limit: i32| -> i32 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % limit as u64) as i32
        };
        let radii = [0, 8, 16, 24, 27, 48, 64];
        for map in &dotaoss_core::MAPS {
            let field = Clearance::of_map(map);
            assert!(!field.large_circles.is_empty());
            for way in 0..400 {
                let from = Vec2::from_ints(draw(rules::MAP_SIZE), draw(rules::MAP_SIZE));
                let mut to = Vec2::from_ints(draw(rules::MAP_SIZE), draw(rules::MAP_SIZE));
                // Most ways in play are short, and some end where four nodes meet.
                if way % 2 == 0 {
                    let step = |v: i32| v + draw(512) - 256;
                    let step = [from.x.to_int(), from.y.to_int()].map(step);
                    to = dotaoss_core::clamp_to_map(Vec2::from_ints(step[0], step[1]));
                }
                if way % 3 == 0 {
                    to = meeting_of_nodes(to);
                }
                let radius = rules::units(radii[draw(radii.len() as i32) as usize]);
                for escape in [false, true] {
                    let expected = brute_force_segment_clear(&field, from, to, radius, escape);
                    assert_eq!(
                        field.segment_clear(from, to, radius, escape),
                        expected,
                        "map {} from={from:?} to={to:?} radius={radius:?} escape={escape}",
                        map.id.0
                    );
                }
            }
        }
    }

    /// Where four nodes meet, near a spot.
    fn meeting_of_nodes(near: Vec2) -> Vec2 {
        let meeting = |v: Fixed| v.to_int() / NODE * NODE + NODE / 2;
        Vec2::from_ints(meeting(near.x), meeting(near.y))
    }

    #[test]
    fn a_way_that_ends_where_four_nodes_meet_is_clear_on_open_ground() {
        let field = Clearance::open();
        let far = rules::MAP_SIZE - 200;
        let spots = [
            (200, 200),
            (far, 200),
            (200, far),
            (far, far),
            (6400, 9600),
            (9600, 6400),
        ]
        .map(|(x, y)| meeting_of_nodes(Vec2::from_ints(x, y)));
        for from in spots {
            for to in spots {
                let clear = field.segment_clear(from, to, rules::units(24), false);
                assert!(clear, "from={from:?} to={to:?}");
            }
        }
    }

    fn brute_force_segment_clear(
        field: &Clearance,
        from: Vec2,
        to: Vec2,
        radius: Fixed,
        escape: bool,
    ) -> bool {
        let mut cells =
            (0..rules::GRID_CELLS).flat_map(|cy| (0..rules::GRID_CELLS).map(move |cx| (cx, cy)));
        field
            .circles()
            .iter()
            .all(|&(at, theirs)| !circle_stops(at, theirs, from, to, radius, escape))
            && cells.all(|(cx, cy)| {
                field.blocked.cell_open(cx, cy) || !cell_stops((cx, cy), from, to, radius, escape)
            })
    }
}
