//! Working out who sees what.

use std::hash::BuildHasher;

use bota_core::{CellGrid, SightBlock, kind_def, rules};
use bota_proto::{Fixed, Target, Team, UnitKind, Vec2};
use rustc_hash::FxBuildHasher;

use crate::game::{
    Entity, EntityAllocator, EventVisibility, Exposure, ExposureCell, FowViewer, Ground, Hull,
    Spots, Stats, Table, Transform, Visibility, World,
};

mod audit;
mod sources;

pub use audit::{HeroVisionAudit, VisionCreditSource, VisionSourceKind};
pub(crate) use sources::SightSources;

pub(crate) type DetectionSight = (Team, Vec2, i32, i32, bool);

/// What working out sight reads and writes.
pub struct SightCx<'a> {
    pub pits: &'static [bota_core::PitZone],
    pub entities: &'a EntityAllocator,
    pub transform: &'a Table<Transform>,
    pub team: &'a Table<Team>,
    pub kind: &'a Table<UnitKind>,
    /// How far each entity sees.
    pub stats: &'a Table<Stats>,
    /// Bound radii, for edge-inclusive True Sight checks (live Dota 7.42).
    pub hull: &'a Table<Hull>,
    pub ground: &'a Ground,
    /// Which cells stop a sight line.
    pub sight_block: &'a SightBlock,
    /// Sight strikes showed the sides struck at.
    pub exposure: &'a Table<Exposure>,
    /// Sight shown around a spot for a while, unobstructed where it flies: where a Town
    /// Portal Scroll lands, a reincarnation's, and projectile/ability temporary sights.
    pub scroll_sights: &'a [(Team, Vec2, i32, bool)],
    /// Active FOW viewers (with optional True Sight radius, e.g. Gem of True Sight active scan).
    pub fow_viewers: &'a [FowViewer],
    /// Extra vision + True Sight sources: `(team, at, vision_radius, true_sight_radius, flying)`
    /// (dropped Gems on the ground and Wave D True Sight zones).
    pub remnant_sights: &'a [RemnantSight],
    pub extra_true_sights: &'a [DetectionSight],
    /// The tick being worked out, for which of that sight still shows.
    pub tick: u32,
    /// Where the answer goes.
    pub visibility: &'a mut Table<Visibility>,
    /// Reused buffers the tables are read into.
    pub sight: &'a mut SightScratch,
}

/// The scratch a pass of sight works in, kept between passes.
#[derive(Clone, Default)]
pub struct SightScratch {
    /// Pit volumes of the current map, applied to ground and flying sight.
    pub(crate) pits: &'static [bota_core::PitZone],
    /// One row per live entity.
    rows: Vec<SightRow>,
    /// Every entity whose side and ordinary sight are worth asking about.
    viewers: Vec<SightViewer>,
    /// Every entity whose side and true sight are worth asking about.
    true_viewers: Vec<SightViewer>,
    /// Every row that stands somewhere and has sight to write, by where.
    spots: Spots<u32>,
    /// Which row of [`SightScratch::rows`] each entity slot was read into,
    /// `u32::MAX` for none: the rows are looked up by entity on every view.
    row_at: Vec<u32>,
    /// What every entity that moved or came into the world since the pass
    /// was judged to be seen by where it stood at the tick's end, by entity
    /// slot: worked out once a tick rather than on every view.
    judged: Vec<Option<Judged>>,
    /// What every entity whose row no longer holds as the tick's walk begins
    /// was judged to be seen by then, by entity slot; empty outside the walk.
    walk_start: Vec<Option<Judged>>,
    /// The sight block the last pass traced against: a later felled or planted tree lays
    /// another before the views are judged, and an audit replays the pass on this one.
    pass_block: Option<SightBlock>,
    /// The sight block [`SightScratch::judged`] was judged against.
    judged_block: Option<SightBlock>,
    /// Whether the last pass shared each side's sight with the other (`-allvision`), as the
    /// table it wrote holds it: the cheat may be turned off or on after the pass.
    pub(crate) pass_shared: bool,
    lines: SightLines,
    #[cfg(test)]
    verify_trace: bool,
}

/// Visibility clips depend on exact endpoints. Range, detection and hiding
/// can change while a line stays the same and are checked on every pass.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SightLine {
    from: Vec2,
    to: Vec2,
    tier: u8,
}

#[derive(Clone, Default)]
struct SightLines {
    block: Option<SightBlock>,
    // Direct-mapped so new moving targets cannot grow the cache.
    entries: Vec<Option<(SightLine, bool)>>,
    #[cfg(test)]
    hits: usize,
}

impl SightLines {
    const CAPACITY: usize = 1 << 15;

    fn use_block(&mut self, block: &SightBlock) {
        if self
            .block
            .as_ref()
            .is_none_or(|old| !old.same_layout(block))
        {
            self.block = Some(block.clone());
            self.entries.fill(None);
        }
    }

    fn clear(&mut self, viewer: SightViewer, to: Vec2, block: &SightBlock) -> bool {
        if self.entries.is_empty() {
            self.entries.resize(Self::CAPACITY, None);
        }
        let line = SightLine {
            from: viewer.from,
            to,
            tier: viewer.tier,
        };
        let index = FxBuildHasher.hash_one(line) as usize & (Self::CAPACITY - 1);
        let slot = &mut self.entries[index];
        if let Some((cached, clear)) = *slot
            && cached == line
        {
            #[cfg(test)]
            {
                self.hits += 1;
            }
            return clear;
        }
        let clear = block.clear(line.from, line.tier, line.to);
        *slot = Some((line, clear));
        clear
    }
}

/// One entity judged afresh against the eyes of the last pass.
#[derive(Clone, Copy)]
struct Judged {
    entity: Entity,
    at: Option<Vec2>,
    team: Option<Team>,
    seen: Visibility,
    /// How it hid as it was judged, for an audit to judge it alike later.
    hides: bool,
    true_sight_immune: bool,
    pack_hunter_reveal: Visibility,
}

impl SightScratch {
    pub fn new() -> SightScratch {
        SightScratch::default()
    }

    #[cfg(test)]
    pub(crate) fn verify_fresh_trace(&mut self) {
        self.verify_trace = true;
    }

    #[cfg(test)]
    pub(crate) fn cached_line_hits(&self) -> usize {
        self.lines.hits
    }
}

/// One entity as the sight system reads it: what it is, where it stands and
/// which sides see it.
#[derive(Clone)]
struct SightRow {
    entity: Entity,
    team: Option<Team>,
    at: Option<Vec2>,
    vision: Fixed,
    true_sight: Fixed,
    bound: Fixed,
    kind: Option<UnitKind>,
    /// Whether ordinary sight misses it.
    hides: bool,
    true_sight_immune: bool,
    pack_hunter_reveal: Visibility,
    /// Whether it flies, and sees past height and trees as a flyer does.
    flying: bool,
    tier: u8,
    /// Which sides see it, as the table has it.
    seen: Option<Visibility>,
    /// The side it sees for besides its own, and how far, on the ground.
    grant: Option<(Team, Fixed)>,
}

/// Whether a viewer's sight serves a side: its own, and the neutrals', who
/// share the vision of both teams (Liquipedia, *Neutral Creeps*, Drawing
/// Aggro: "Neutral creeps have shared vision with both teams", so whoever
/// strikes a camp or runs from it through the trees stays in their sight).
fn serves(viewer: Team, side: Team) -> bool {
    viewer == side || side == Team::Neutral
}

/// An active Aether Remnant's watch lane and optional non-ward detection.
pub(crate) type RemnantSight = (Team, Vec2, Vec2, i32, i32);

/// One entity that can see: where from, how far, and how far true sight
/// reaches.
#[derive(Clone, Copy)]
struct SightViewer {
    side: Team,
    from: Vec2,
    vision: Fixed,
    true_sight: Fixed,
    tier: u8,
    /// Whether it sees past height and trees.
    flying: bool,
    path_end: Option<Vec2>,
    /// The entity whose sight it is, for trusted audits that credit sources.
    origin: ViewerOrigin,
    /// The credited source it was as the pass gathered it, an audit's to read: a ward
    /// killed or a Watcher put out later in the tick keeps its credit for that pass.
    credit: Option<VisionCreditSource>,
}

/// Where a viewer's sight comes from. Read by audits alone: no sight depends on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewerOrigin {
    /// A circle shown to a side: a strike, a scroll, a reveal, a FOW viewer.
    Shown,
    /// A unit's own sight.
    Unit(Entity),
    /// The sight a unit grants a side besides its own: a lit Watcher's.
    Grant(Entity),
}

impl SightViewer {
    fn reaches(self, at: Vec2) -> bool {
        self.path_end.map_or_else(
            || self.from.within(at, self.vision),
            |end| {
                bota_core::segment_distance_squared(at, self.from, end) <= self.vision.squared_raw()
            },
        )
    }

    fn reaches_tier(self, at: Vec2, tier: u8, pits: &[bota_core::PitZone]) -> bool {
        (self.flying || self.tier >= tier)
            && self.reaches(at)
            && bota_core::pit_sight_clear(pits, self.from, at)
    }

    /// Whether its ordinary sight serves a side at a spot of a tier, over an open line.
    fn sees_spot(
        self,
        team: Team,
        at: Vec2,
        tier: u8,
        cx: (&[bota_core::PitZone], &SightBlock),
    ) -> bool {
        let (pits, sight_block) = cx;
        serves(self.side, team)
            && self.reaches(at)
            && bota_core::pit_sight_clear(pits, self.from, at)
            && (self.flying || (self.tier >= tier && sight_block.clear(self.from, self.tier, at)))
    }

    fn detects(self, team: Team, row: &SightRow, at: Vec2) -> bool {
        serves(self.side, team)
            && self.from.within(at, self.true_sight + row.bound)
            && !(self.path_end.is_some()
                && row.kind.is_some_and(|kind| {
                    kind_def(kind).target_class == bota_core::TargetClass::Ward
                }))
    }
}

/// Rewrites who sees each entity that has a row of sight.
///
/// A side always sees its own, and both sides see every building. Past
/// that, a side sees what one of its viewers has in range, on ground no
/// higher than its own, along an open sight line. A strike shows the side
/// struck at a circle around the striker the same way, see
/// [`World::expose`]. What hides is seen by the other side only where that
/// side's true sight also reaches it.
pub fn visibility_system(mut cx: SightCx<'_>) {
    cx.read_rows();
    let sight = cx.sight;
    sight.index_rows();
    sight.judged.clear();
    sight.gather_viewers();
    sight.gather_exposures(cx.exposure, cx.tick, cx.ground);
    sight.gather_extra_viewers(
        cx.scroll_sights,
        cx.fow_viewers,
        cx.extra_true_sights,
        cx.remnant_sights,
        cx.ground,
    );
    sight.reset_rows();
    sight.pass_block = Some(cx.sight_block.clone());
    sight.trace(cx.sight_block);
    for row in &mut sight.rows {
        hide_row(row, &sight.true_viewers);
    }
    #[cfg(test)]
    if sight.verify_trace {
        sight.assert_fresh_trace(cx.sight_block);
    }
    sight.write_visibility(cx.visibility);
}

impl SightCx<'_> {
    fn read_rows(&mut self) {
        let Self {
            pits,
            entities,
            transform,
            team,
            kind,
            stats,
            hull,
            ground,
            visibility,
            sight,
            ..
        } = self;
        sight.pits = pits;
        sight.rows.clear();
        for entity in entities.iter() {
            let at = transform.get(entity).map(|t| t.pos);
            let stats = stats.get(entity);
            // What a client works sight out within: a unit that sees farther is one of a kind
            // bota_core::max_vision does not list.
            let farthest = Fixed::from_int(bota_core::MAX_VISION);
            debug_assert!(
                stats.is_none_or(|s| s.vision <= farthest),
                "a unit sees farther than bota_core::MAX_VISION: list its kind in max_vision"
            );
            debug_assert!(
                stats
                    .and_then(|s| s.vision_grant)
                    .is_none_or(|(_, radius)| radius <= farthest),
                "a vision grant sees farther than bota_core::MAX_VISION"
            );
            let entity_kind = kind.get(entity).copied();
            sight.rows.push(SightRow {
                entity,
                team: team.get(entity).copied(),
                at,
                vision: stats.zip(at).map_or(Fixed::ZERO, |(s, at)| {
                    bota_core::pit_vision(s.vision, s.pit_blind, at, pits)
                }),
                true_sight: stats.map_or(Fixed::ZERO, |s| s.true_sight),
                bound: true_sight_bound(hull.get(entity), entity_kind),
                kind: entity_kind,
                hides: stats.is_some_and(|s| s.hides),
                true_sight_immune: stats.is_some_and(|s| s.true_sight_immune),
                flying: stats.is_some_and(|s| s.flying_vision),
                tier: at.map_or(0, |at| ground.tier(at)),
                seen: visibility.get(entity).copied(),
                grant: stats.and_then(|s| s.vision_grant),
                pack_hunter_reveal: stats.map_or(Visibility::NONE, |s| s.pack_hunter_reveal),
            });
        }
    }
}

impl SightScratch {
    fn gather_extra_viewers(
        &mut self,
        scroll_sights: &[(Team, Vec2, i32, bool)],
        fow_viewers: &[FowViewer],
        extra_true_sights: &[DetectionSight],
        remnant_sights: &[RemnantSight],
        ground: &Ground,
    ) {
        for &(side, at, radius, flying) in scroll_sights {
            self.viewers.push(reveal(side, at, radius, flying, ground));
        }
        for viewer in fow_viewers {
            let mut entry = reveal(viewer.side, viewer.at, viewer.radius, viewer.flying, ground);
            entry.true_sight = viewer.true_sight_radius;
            if viewer.radius > 0 {
                self.viewers.push(entry);
            }
            if viewer.true_sight_radius > Fixed::ZERO {
                self.true_viewers.push(entry);
            }
        }
        for &(side, at, vision_radius, true_sight_radius, flying) in extra_true_sights {
            let mut viewer = reveal(side, at, vision_radius, flying, ground);
            viewer.true_sight = Fixed::from_int(true_sight_radius);
            if vision_radius > 0 {
                self.viewers.push(viewer);
            }
            if true_sight_radius > 0 {
                self.true_viewers.push(viewer);
            }
        }
        for &(side, origin, end, radius, detection) in remnant_sights {
            let mut viewer = reveal(side, origin, radius, true, ground);
            viewer.path_end = Some(end);
            viewer.true_sight = Fixed::from_int(detection);
            self.viewers.push(viewer);
            if detection > 0 {
                self.true_viewers.push(viewer);
            }
        }
    }

    fn write_visibility(&self, visibility: &mut Table<Visibility>) {
        for row in &self.rows {
            let (Some(seen), Some(slot)) = (row.seen, visibility.get_mut(row.entity)) else {
                continue;
            };
            *slot = seen;
            if !row.true_sight_immune && row.at.is_some() {
                for side in [Team::Radiant, Team::Dire, Team::Neutral] {
                    if row.pack_hunter_reveal.by(side) {
                        slot.add(side);
                    }
                }
            }
        }
    }

    /// Every row that can see, by ordinary sight and by true sight.
    fn gather_viewers(&mut self) {
        self.viewers.clear();
        self.true_viewers.clear();
        for row in &self.rows {
            let (Some(side), Some(from)) = (row.team, row.at) else {
                continue;
            };
            let viewer = SightViewer {
                side,
                from,
                vision: row.vision,
                true_sight: row.true_sight,
                tier: row.tier,
                flying: row.flying,
                path_end: None,
                origin: ViewerOrigin::Unit(row.entity),
                credit: None,
            };
            if row.vision > Fixed::ZERO {
                self.viewers.push(viewer);
            }
            if row.true_sight > Fixed::ZERO {
                self.true_viewers.push(viewer);
            }
        }
        for row in &self.rows {
            if let (Some((side, vision)), Some(from)) = (row.grant, row.at) {
                self.viewers.push(SightViewer {
                    side,
                    from,
                    vision,
                    true_sight: Fixed::ZERO,
                    tier: row.tier,
                    flying: false,
                    path_end: None,
                    origin: ViewerOrigin::Grant(row.entity),
                    credit: None,
                });
            }
        }
    }

    /// Whether a side's sight takes in a cell: one of its viewers reaches the
    /// cell's centre, from ground no lower, over an open line.
    pub(crate) fn sees_cell(
        &mut self,
        side: Team,
        cell: (usize, usize),
        ground: &Ground,
        sight_block: &SightBlock,
    ) -> bool {
        self.lines.use_block(sight_block);
        let at = CellGrid::cell_center(cell);
        let tier = ground.tier(at);
        let eligible =
            |viewer: SightViewer| viewer.side == side && viewer.reaches_tier(at, tier, self.pits);
        let visible = self
            .viewers
            .iter()
            .copied()
            .filter(|&viewer| eligible(viewer))
            .any(|viewer| viewer.flying || self.lines.clear(viewer, at, sight_block));
        #[cfg(test)]
        if self.verify_trace {
            let fresh = self
                .viewers
                .iter()
                .copied()
                .filter(|&viewer| eligible(viewer))
                .any(|viewer| viewer.flying || sight_block.clear(viewer.from, viewer.tier, at));
            assert_eq!(visible, fresh, "tree sight for {side:?} at {cell:?}");
        }
        visible
    }

    /// The row the last pass read an entity into, if it read one.
    fn row_of(&self, entity: Entity) -> Option<&SightRow> {
        let at = *self.row_at.get(entity.index().0 as usize)?;
        self.rows
            .get(at as usize)
            .filter(|row| row.entity == entity)
    }

    /// Indexes the rows by entity slot, for [`SightScratch::row_of`].
    fn index_rows(&mut self) {
        self.row_at.clear();
        for (at, row) in self.rows.iter().enumerate() {
            let slot = row.entity.index().0 as usize;
            if self.row_at.len() <= slot {
                self.row_at.resize(slot + 1, u32::MAX);
            }
            self.row_at[slot] = at as u32;
        }
    }

    /// Whether one side sees a row, judged against the viewers of the last
    /// pass as [`visibility_system`] judges every row: its own side always,
    /// both sides a building, otherwise a viewer in reach over an open line,
    /// and for what hides, true sight as well.
    fn sees_row(&self, team: Team, row: &SightRow, sight_block: &SightBlock) -> bool {
        self.sees_row_where(team, row, sight_block, |_| true)
    }

    /// As [`SightScratch::sees_row`], with ordinary sight from the viewers `keep` refuses
    /// left out; true sight and every other way of being seen stay as they are.
    fn sees_row_where(
        &self,
        team: Team,
        row: &SightRow,
        sight_block: &SightBlock,
        keep: impl Fn(&SightViewer) -> bool,
    ) -> bool {
        if row.team == Some(team) {
            return true;
        }
        if team != Team::Neutral && row.kind.is_some_and(|kind| kind_def(kind).always_seen) {
            return true;
        }
        let Some(at) = row.at else {
            return false;
        };
        if row.true_sight_immune {
            return false;
        }
        if row.pack_hunter_reveal.by(team) {
            return true;
        }
        let seen = self.reaches_where(team, at, row.tier, sight_block, keep);
        seen && (!row.hides
            || row.team.is_none()
            || self
                .true_viewers
                .iter()
                .any(|viewer| viewer.detects(team, row, at)))
    }

    fn reaches(&self, team: Team, at: Vec2, tier: u8, sight_block: &SightBlock) -> bool {
        self.reaches_where(team, at, tier, sight_block, |_| true)
    }

    fn reaches_where(
        &self,
        team: Team,
        at: Vec2,
        tier: u8,
        sight_block: &SightBlock,
        keep: impl Fn(&SightViewer) -> bool,
    ) -> bool {
        self.viewers.iter().any(|viewer| {
            keep(viewer) && viewer.sees_spot(team, at, tier, (self.pits, sight_block))
        })
    }

    /// Every circle a strike still shows, as a viewer of the side struck at.
    fn gather_exposures(&mut self, exposure: &Table<Exposure>, tick: u32, ground: &Ground) {
        for row in &self.rows {
            let Some(Exposure(cells)) = exposure.get(row.entity) else {
                continue;
            };
            for (side, cell) in [Team::Radiant, Team::Dire, Team::Neutral]
                .into_iter()
                .zip(cells)
            {
                if let Some(cell) = cell.filter(|cell| tick <= cell.until) {
                    let radius = rules::STRIKE_REVEAL_RADIUS;
                    self.viewers
                        .push(reveal(side, cell.at, radius, cell.flying, ground));
                }
            }
        }
    }

    /// Every row seen by its own side alone, and a building by both.
    fn reset_rows(&mut self) {
        for row in &mut self.rows {
            reset_row(row);
        }
    }

    /// Adds each viewer's side to every row it sees, walking only the rows
    /// within the square its vision spans.
    fn trace(&mut self, sight_block: &SightBlock) {
        self.lines.use_block(sight_block);
        self.spots.clear();
        for (index, row) in self.rows.iter().enumerate() {
            if let (Some(at), Some(_)) = (row.at, row.seen) {
                self.spots.push(at, index as u32);
            }
        }
        self.spots.sort();
        for &viewer in &self.viewers {
            let path = viewer.path_end.map_or(0, |end| {
                bota_core::isqrt64(end.distance_squared(viewer.from))
            });
            let reach = i64::from(viewer.vision.raw).abs() + path;
            for index in self.spots.around(viewer.from, reach) {
                let row = &mut self.rows[index as usize];
                let (Some(at), Some(seen)) = (row.at, row.seen.as_mut()) else {
                    continue;
                };
                if (seen.by(viewer.side) && seen.by(Team::Neutral))
                    || !viewer.reaches_tier(at, row.tier, self.pits)
                {
                    continue;
                }
                if viewer.flying || self.lines.clear(viewer, at, sight_block) {
                    seen.add(viewer.side);
                    seen.add(Team::Neutral);
                }
            }
        }
    }

    #[cfg(test)]
    fn assert_fresh_trace(&self, block: &SightBlock) {
        for observed in &self.rows {
            let mut fresh = observed.clone();
            reset_row(&mut fresh);
            if let (Some(at), Some(seen)) = (fresh.at, fresh.seen.as_mut()) {
                for viewer in &self.viewers {
                    if viewer.reaches_tier(at, fresh.tier, self.pits)
                        && (viewer.flying || block.clear(viewer.from, viewer.tier, at))
                    {
                        seen.add(viewer.side);
                        seen.add(Team::Neutral);
                    }
                }
            }
            hide_row(&mut fresh, &self.true_viewers);
            assert_eq!(observed.seen, fresh.seen, "sight for {:?}", observed.entity);
        }
    }
}

fn reset_row(row: &mut SightRow) {
    let Some(seen) = row.seen.as_mut() else {
        return;
    };
    *seen = Visibility::NONE;
    if let Some(side) = row.team {
        seen.add(side);
    }
    if row.kind.is_some_and(|kind| kind_def(kind).always_seen) {
        seen.add(Team::Radiant);
        seen.add(Team::Dire);
    }
}

/// Takes what hides away from every side whose true sight does not reach it.
fn hide_row(row: &mut SightRow, true_viewers: &[SightViewer]) {
    if !row.hides && !row.true_sight_immune {
        return;
    }
    let (Some(side), Some(at), Some(already)) = (row.team, row.at, row.seen) else {
        return;
    };
    let mut seen = Visibility::NONE;
    seen.add(side);
    if !row.true_sight_immune {
        for viewer in true_viewers {
            for team in [Team::Radiant, Team::Dire, Team::Neutral] {
                if team != side && already.by(team) && viewer.detects(team, row, at) {
                    seen.add(team);
                }
            }
        }
    }
    row.seen = Some(seen);
}

/// Maximum concurrent FOW viewers across a match (bounded DoS cap against `-wtf` spam of
/// Crystal Nova, Gem of True Sight active scans, Homing Missile vision, hooks, etc.).
pub const MAX_FOW_VIEWERS: usize = 128;

/// The viewer a circle of sight shown to a side stands for: a scroll's
/// landing, which flies, or a strike's circle.
fn reveal(side: Team, at: Vec2, radius: i32, flying: bool, ground: &Ground) -> SightViewer {
    SightViewer {
        side,
        from: at,
        vision: rules::units(radius),
        true_sight: Fixed::ZERO,
        tier: ground.tier(at),
        flying,
        path_end: None,
        origin: ViewerOrigin::Shown,
        credit: None,
    }
}

/// Target bound radius added to True Sight aura checks (live Dota 7.42:
/// `dist(center, center) <= true_sight + target_bound`, with 8u for hull-less wards).
fn true_sight_bound(hull: Option<&Hull>, kind: Option<UnitKind>) -> Fixed {
    hull.map_or_else(
        || {
            if kind == Some(UnitKind::Ward) {
                rules::units(rules::WARD_TRUE_SIGHT_BOUND)
            } else {
                Fixed::ZERO
            }
        },
        |h| h.bound,
    )
}

impl World {
    /// Gives a side unobstructed sight `radius` around `at` for `ticks`:
    /// Dota's FOW viewer, which a hook's latch leaves. With
    /// [`MAX_FOW_VIEWERS`] showing, the oldest viewer is evicted.
    pub fn add_fow_viewer(&mut self, side: Team, at: Vec2, radius: i32, ticks: u32) {
        self.push_fow_viewer(side, at, radius, Fixed::ZERO, ticks, true);
    }

    /// Gives a side unobstructed sight `vision_radius` and True Sight `true_sight_radius`
    /// around `at` for `duration_ticks` (e.g. Gem of True Sight active scan).
    pub fn add_fow_viewer_with_truesight(
        &mut self,
        side: Team,
        at: Vec2,
        vision_radius: i32,
        true_sight_radius: Fixed,
        duration_ticks: u32,
    ) {
        self.push_fow_viewer(
            side,
            at,
            vision_radius,
            true_sight_radius,
            duration_ticks,
            true,
        );
    }

    /// Gives a side ground sight `radius` around `at` for `ticks` (blocked by
    /// higher ground and trees): Sentry Ward placement vision and hero death linger.
    pub fn add_ground_fow_viewer(&mut self, side: Team, at: Vec2, radius: i32, ticks: u32) {
        self.push_fow_viewer(side, at, radius, Fixed::ZERO, ticks, false);
    }

    fn push_fow_viewer(
        &mut self,
        side: Team,
        at: Vec2,
        radius: i32,
        true_sight_radius: Fixed,
        ticks: u32,
        flying: bool,
    ) {
        if self.fow_viewers.len() >= MAX_FOW_VIEWERS {
            let evicted = self.fow_viewers.remove(0);
            self.evict_gem_scan_for_viewer(evicted);
        }
        self.fow_viewers.push(FowViewer {
            side,
            at,
            radius,
            until: self.tick + ticks,
            flying,
            true_sight_radius,
        });
    }

    /// Drops any FOW viewers whose duration has expired.
    pub(crate) fn expire_fow_viewers(&mut self) {
        let tick = self.tick;
        self.fow_viewers.retain(|viewer| viewer.until > tick);
        self.prune_gem_scans();
        self.sync_mark_sights();
    }
}

impl World {
    /// Shows the side a strike was aimed at a circle of
    /// [`rules::STRIKE_REVEAL_RADIUS`] around where the striker stands, for
    /// [`rules::STRIKE_REVEAL_TICKS`] from the next sight pass on.
    ///
    /// A striker shows each side one circle at most: striking again moves
    /// it, starts its time afresh, and, while the last one still showed,
    /// makes it see past height and trees. A strike at one's own side shows
    /// nothing.
    pub fn expose(&mut self, striker: Entity, on: Entity) {
        let (Some(mine), Some(theirs)) =
            (self.team.get(striker).copied(), self.team.get(on).copied())
        else {
            return;
        };
        let Some(at) = self.pos(striker) else {
            return;
        };
        if mine == theirs {
            return;
        }
        let tick = self.tick;
        let mut exposure = self.exposure.get(striker).copied().unwrap_or_default();
        let cell = &mut exposure.0[theirs as usize];
        let flying = cell.is_some_and(|cell| tick <= cell.until);
        *cell = Some(ExposureCell {
            at,
            until: tick + rules::STRIKE_REVEAL_TICKS,
            flying,
        });
        self.exposure.insert(striker, exposure);
    }

    /// Shows a caster to the side of the unit its spell went off at, when
    /// that unit stands within [`rules::CAST_REVEAL_RANGE`] of it.
    pub fn expose_caster(&mut self, caster: Entity, target: Target) {
        let (Target::Unit(id) | Target::VectorUnit { unit: id, .. }) = target else {
            return;
        };
        let Some(mark) = self.of_wire(id) else {
            return;
        };
        let (Some(from), Some(to)) = (self.transform.get(caster), self.transform.get(mark)) else {
            return;
        };
        if from
            .pos
            .within(to.pos, rules::units(rules::CAST_REVEAL_RANGE))
        {
            self.expose(caster, mark);
        }
    }

    /// With `-allvision` on, each side sees whatever either side sees.
    pub(crate) fn share_vision(&mut self) {
        for entity in self.entities.iter() {
            if let Some(seen) = self.visibility.get_mut(entity)
                && (seen.by(Team::Radiant) || seen.by(Team::Dire))
            {
                seen.add(Team::Radiant);
                seen.add(Team::Dire);
            }
        }
    }

    /// Ground sight from the same witnesses that authorize positions in a snapshot.
    pub(crate) fn sight_reaches_point(&self, viewer: Team, at: Vec2) -> bool {
        self.sight_scratch
            .reaches(viewer, at, self.ground.tier(at), &self.sight_block)
    }

    /// Whether a side sees a point on the map, worked out live from its
    /// viewers' ordinary sight and the circles strikes showed it; with
    /// `-allvision` on, either side's.
    pub fn can_see_point(&self, team: Team, at: Vec2) -> bool {
        if self.fog_lifted() && team != Team::Neutral {
            return true;
        }
        if self.all_vision && team != Team::Neutral {
            return self.side_sees_point(Team::Radiant, at) || self.side_sees_point(Team::Dire, at);
        }
        self.side_sees_point(team, at)
    }

    /// Whether one side's own sight reaches a point.
    fn side_sees_point(&self, team: Team, at: Vec2) -> bool {
        let target_tier = self.ground.tier(at);
        if self.strike_exposes_point(team, at, target_tier) {
            return true;
        }
        let tick = self.tick;
        let landing = self
            .temporary_sights()
            .chain(self.linear_wave_sights())
            .chain(
                self.fow_viewers
                    .iter()
                    .filter(move |viewer| viewer.until > tick)
                    .map(|viewer| (viewer.side, viewer.at, viewer.radius, viewer.flying)),
            )
            .chain(self.ground_zone_sights())
            .chain(self.active_base_blockers().iter().map(|blocker| {
                (
                    blocker.team,
                    blocker.at,
                    bota_core::BASE_BLOCKER_VISION,
                    false,
                )
            }))
            .any(|(side, from, radius, flying)| {
                side == team
                    && from.within(at, rules::units(radius))
                    && bota_core::pit_sight_clear(self.map.boss_zones, from, at)
                    && (flying
                        || (self.ground.tier(from) >= target_tier
                            && self.sight_block.clear(from, self.ground.tier(from), at)))
            });
        landing
            || self
                .aether_remnant_sights()
                .any(|(side, from, to, radius, _)| {
                    side == team
                        && bota_core::pit_sight_clear(self.map.boss_zones, from, at)
                        && bota_core::segment_distance_squared(at, from, to)
                            <= rules::units(radius).squared_raw()
                })
            || self.unit_sees_point(team, at, target_tier)
    }

    fn strike_exposes_point(&self, team: Team, at: Vec2, target_tier: u8) -> bool {
        self.entities.iter().any(|entity| {
            let Some(Some(cell)) = self.exposure.get(entity).map(|e| e.0[team as usize]) else {
                return false;
            };
            if !bota_core::pit_sight_clear(self.map.boss_zones, cell.at, at)
                || self.tick > cell.until
                || !cell
                    .at
                    .within(at, rules::units(rules::STRIKE_REVEAL_RADIUS))
            {
                return false;
            }
            let tier = self.ground.tier(cell.at);
            cell.flying || (tier >= target_tier && self.sight_block.clear(cell.at, tier, at))
        })
    }

    fn unit_sees_point(&self, team: Team, at: Vec2, target_tier: u8) -> bool {
        self.entities.iter().any(|entity| {
            let (Some(from), Some(stats)) = (self.pos(entity), self.stats.get(entity)) else {
                return false;
            };
            let (reach, flies) = if self.team.get(entity) == Some(&team) {
                (
                    bota_core::pit_vision(stats.vision, stats.pit_blind, from, self.map.boss_zones),
                    stats.flying_vision,
                )
            } else {
                match stats.vision_grant {
                    Some((side, reach)) if side == team => (reach, false),
                    _ => return false,
                }
            };
            if reach <= Fixed::ZERO
                || !from.within(at, reach)
                || !bota_core::pit_sight_clear(self.map.boss_zones, from, at)
            {
                return false;
            }
            let viewer_tier = self.ground.tier(from);
            flies || (viewer_tier >= target_tier && self.sight_block.clear(from, viewer_tier, at))
        })
    }

    /// Whether a side's views show an entity: what the tick's sight found,
    /// for an entity that stands where that sight found it. One that moved
    /// since (blinked, was carried, flew) or was put into the world since (a
    /// missile let go, what a fall leaves) is judged where it now stands,
    /// against the same eyes: a view shows what stands where its side has
    /// sight, wherever it came from, and never a unit where its side could
    /// not see it.
    pub fn shows(&self, team: Team, entity: Entity) -> bool {
        self.shows_in(team, entity, self.fog_lifted())
    }

    /// [`World::shows`] with the match's end lifting the fog or not.
    fn shows_in(&self, team: Team, entity: Entity, lifted: bool) -> bool {
        if self.specialist_substituted(entity) {
            return false;
        }
        if self.trance_reveals(team, entity) {
            return true;
        }
        let Some(seen) = self.visibility.get(entity) else {
            return false;
        };
        if lifted && team != Team::Neutral {
            return true;
        }
        let at = self.pos(entity);
        let side = self.team.get(entity).copied();
        let sight = &self.sight_scratch;
        if sight
            .row_of(entity)
            .is_some_and(|row| row.at == at && row.team == side)
        {
            return seen.by(team);
        }
        let judged = sight
            .judged
            .get(entity.index().0 as usize)
            .copied()
            .flatten()
            .filter(|judged| judged.entity == entity && judged.at == at && judged.team == side);
        match judged {
            Some(judged) => judged.seen.by(team),
            None => self.judge(entity, at, side).by(team),
        }
    }

    /// The sides that see an entity standing at `at`, judged against the
    /// eyes of the last pass, see [`World::shows`].
    fn judge(&self, entity: Entity, at: Option<Vec2>, side: Option<Team>) -> Visibility {
        self.judge_row(&self.judged_row(entity, at, side))
    }

    /// The sides that see a judged row, see [`World::judge`].
    fn judge_row(&self, row: &SightRow) -> Visibility {
        let mut seen = Visibility::NONE;
        for team in [Team::Radiant, Team::Dire, Team::Neutral] {
            if self.sight_scratch.sees_row(team, row, &self.sight_block) {
                seen.add(team);
            }
        }
        seen
    }

    /// The row an entity standing at `at` is judged by against the eyes of the last pass:
    /// its own hiding as it is now, and no sight of its own.
    fn judged_row(&self, entity: Entity, at: Option<Vec2>, side: Option<Team>) -> SightRow {
        let stats = self.stats.get(entity);
        let entity_kind = self.kind.get(entity).copied();
        SightRow {
            entity,
            team: side,
            at,
            vision: Fixed::ZERO,
            true_sight: Fixed::ZERO,
            bound: true_sight_bound(self.hull.get(entity), entity_kind),
            kind: entity_kind,
            hides: stats.is_some_and(|stats| stats.hides),
            true_sight_immune: stats.is_some_and(|stats| stats.true_sight_immune),
            flying: stats.is_some_and(|stats| stats.flying_vision),
            tier: at.map_or(0, |at| self.ground.tier(at)),
            seen: None,
            grant: None,
            pack_hunter_reveal: stats.map_or(Visibility::NONE, |s| s.pack_hunter_reveal),
        }
    }

    /// Judges once every entity that moved or came into the world since the
    /// tick's pass of sight, for the views and the orders given on them.
    pub(crate) fn judge_what_moved(&mut self) {
        let mut judged = std::mem::take(&mut self.sight_scratch.judged);
        judged.clear();
        for entity in self.entities.iter() {
            if self.visibility.get(entity).is_none() {
                continue;
            }
            let at = self.pos(entity);
            let side = self.team.get(entity).copied();
            let unmoved = self
                .sight_scratch
                .row_of(entity)
                .is_some_and(|row| row.at == at && row.team == side);
            if unmoved {
                continue;
            }
            self.judge_into(&mut judged, entity, at, side);
        }
        self.sight_scratch.judged = judged;
        self.sight_scratch.judged_block = Some(self.sight_block.clone());
    }

    /// Judges one entity standing at `at` into its slot of `judged`.
    fn judge_into(
        &self,
        judged: &mut Vec<Option<Judged>>,
        entity: Entity,
        at: Option<Vec2>,
        side: Option<Team>,
    ) {
        let slot = entity.index().0 as usize;
        if judged.len() <= slot {
            judged.resize(slot + 1, None);
        }
        let row = self.judged_row(entity, at, side);
        judged[slot] = Some(Judged {
            entity,
            at,
            team: side,
            seen: self.judge_row(&row),
            hides: row.hides,
            true_sight_immune: row.true_sight_immune,
            pack_hunter_reveal: row.pack_hunter_reveal,
        });
    }

    /// Judges, as the tick's walk begins, every entity whose row of the last
    /// pass no longer holds: one moved since (blinked, teleported, carried)
    /// or come into the world, and one that hides now where it did not or no
    /// longer does. See [`World::seen_as_the_walk_began`].
    pub(crate) fn judge_before_the_walk(&mut self) {
        let mut judged = std::mem::take(&mut self.sight_scratch.walk_start);
        judged.clear();
        for entity in self.entities.iter() {
            if self.visibility.get(entity).is_none() {
                continue;
            }
            let at = self.pos(entity);
            let side = self.team.get(entity).copied();
            let stats = self.stats.get(entity);
            let holds = self.sight_scratch.row_of(entity).is_some_and(|row| {
                row.at == at
                    && row.team == side
                    && row.hides == stats.is_some_and(|stats| stats.hides)
                    && row.true_sight_immune == stats.is_some_and(|stats| stats.true_sight_immune)
            });
            if holds {
                continue;
            }
            self.judge_into(&mut judged, entity, at, side);
        }
        self.sight_scratch.walk_start = judged;
    }

    /// Forgets what was judged as the walk began, once it is over.
    pub(crate) fn end_the_walk(&mut self) {
        self.sight_scratch.walk_start.clear();
    }

    /// Whether a side saw an entity as the tick's walk began: as the last
    /// pass found it, or as it was judged then if it changed since.
    pub(crate) fn seen_as_the_walk_began(&self, team: Team, entity: Entity) -> bool {
        let judged = self
            .sight_scratch
            .walk_start
            .get(entity.index().0 as usize)
            .copied()
            .flatten()
            .filter(|judged| judged.entity == entity);
        match judged {
            Some(judged) => {
                judged.seen.by(team)
                    || self.trance_reveals(team, entity)
                    || (self.fog_lifted() && team != Team::Neutral)
            }
            None => self.can_see(team, entity),
        }
    }

    /// Whether an entity a side saw at the last pass had slipped out of its
    /// sight as the walk began: blinked, teleported or carried out of it, or
    /// faded, since.
    pub(crate) fn slipped_out_of_sight(&self, team: Team, entity: Entity) -> bool {
        self.can_see(team, entity) && !self.seen_as_the_walk_began(team, entity)
    }

    /// Where the last sight pass showed a side an entity: the spot it stood
    /// on then, while that side saw it there.
    pub(crate) fn seen_at_last_pass(&self, team: Team, entity: Entity) -> Option<Vec2> {
        let row = self.sight_scratch.row_of(entity)?;
        if !self.can_see(team, entity) {
            return None;
        }
        row.at
    }

    /// Whether a side sees an entity, from what was worked out this tick.
    pub fn can_see(&self, team: Team, entity: Entity) -> bool {
        if self.trance_reveals(team, entity) {
            return true;
        }
        self.visibility
            .get(entity)
            .is_some_and(|seen| seen.by(team) || (self.fog_lifted() && team != Team::Neutral))
    }

    /// Whether the match's end has lifted the fog: once a side has won, both sides see
    /// everything, as Dota's end shows every player the whole map. A draw lifts nothing.
    pub fn fog_lifted(&self) -> bool {
        matches!(self.winner, Some(Team::Radiant | Team::Dire))
    }

    /// Whether a side sees a unit as something befalls it: what its view
    /// would show of it now, see [`World::shows`]. A unit gone from the
    /// world is known to its own side alone.
    pub fn sees_now(&self, team: Team, entity: Entity) -> bool {
        self.team.get(entity) == Some(&team) || self.shows(team, entity)
    }

    /// Side-aware visibility query for combat, targeting, and projectile disjoint checks.
    #[must_use]
    pub fn target_visible_to_side(&self, target: Entity, viewer: Team) -> bool {
        if self.specialist_substituted(target) {
            return false;
        }
        if self.team.get(target) == Some(&viewer) {
            return true;
        }
        if self.trance_reveals(viewer, target) {
            return true;
        }
        let Some(seen) = self.visibility.get(target) else {
            return false;
        };
        if self.fog_lifted() && viewer != Team::Neutral {
            return true;
        }
        let at = self.pos(target);
        let side = self.team.get(target).copied();
        let stats = self.stats.get(target);
        let hides = stats.is_some_and(|s| s.hides);
        let tsi = stats.is_some_and(|s| s.true_sight_immune);
        let reveal = stats.map_or(Visibility::NONE, |s| s.pack_hunter_reveal);
        let live = if self.sight_scratch.row_of(target).is_some_and(|row| {
            row.at == at
                && row.team == side
                && row.hides == hides
                && row.true_sight_immune == tsi
                && row.pack_hunter_reveal == reveal
        }) {
            *seen
        } else {
            self.judge(target, at, side)
        };
        if self.all_vision && viewer != Team::Neutral {
            return live.by(Team::Radiant) || live.by(Team::Dire);
        }
        live.by(viewer)
    }

    /// Who may learn of what befell a unit: its own side, the side `party`
    /// when one is party to it (the one that brought it down), and each side
    /// that sees it as it happens. Seeing the ground it stands on is not
    /// seeing it: a ward hidden there is told of to nobody else.
    pub fn who_may_know(&self, subject: Entity, party: Option<Team>) -> EventVisibility {
        let told = |team| party == Some(team) || self.sees_now(team, subject);
        EventVisibility::of(told(Team::Radiant), told(Team::Dire))
    }

    /// Who may learn of what happened at a spot rather than to a unit, as a
    /// grenade bursting: the sides that see the spot, and always `party`.
    pub fn who_sees_spot(&self, at: Vec2, party: Team) -> EventVisibility {
        let told = |team| party == team || self.can_see_point(team, at);
        EventVisibility::of(told(Team::Radiant), told(Team::Dire))
    }

    /// Who may learn of an action performed by `actor`: its own side and any
    /// opposing side that sees `actor` itself (respecting invisibility, Smoke
    /// of Deceit, and True Sight immunity — never bare ground vision).
    pub fn who_sees_actor_action(&self, actor: Entity) -> EventVisibility {
        EventVisibility::of(
            self.sees_now(Team::Radiant, actor),
            self.sees_now(Team::Dire, actor),
        )
    }

    /// Who may be told which unit dealt something: its own side and each
    /// side that sees it as it happens. Everyone when no unit dealt it or
    /// when a dead seated hero's lingering spell deals damage.
    pub fn who_may_name(&self, dealer: Option<Entity>) -> EventVisibility {
        let Some(dealer) = dealer else {
            return EventVisibility::Everyone;
        };
        if !self.alive(dealer) && self.seat_of(dealer).is_some() {
            return EventVisibility::Everyone;
        }
        EventVisibility::of(
            self.sees_now(Team::Radiant, dealer),
            self.sees_now(Team::Dire, dealer),
        )
    }
}
