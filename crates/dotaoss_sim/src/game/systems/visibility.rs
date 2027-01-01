//! Working out who sees what.

use dotaoss_core::vision::SightLines;
use dotaoss_core::{CellGrid, ModifierKind, SightBlock, SightCone, kind_def, rules};
use dotaoss_proto::{Fixed, SlotId, Target, Team, UnitKind, Vec2};

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{
    Entity, EntityAllocator, EventVisibility, Exposure, ExposureCell, FowViewer, Ground, Hull,
    Modifier, Spots, Stats, Table, Transform, Visibility, World,
};

mod audit;
mod sources;

pub use audit::{HeroVisionAudit, VisionCreditSource, VisionSourceKind};
use sources::OrdinarySources;
pub use sources::SightSources;

pub type DetectionSight = (Team, Vec2, i32, i32, bool, Option<SlotId>, bool);

pub fn effect_caster_team(
    held: &Modifier,
    teams: &Table<Team>,
    entities: &EntityAllocator,
) -> Option<Team> {
    let source = held.source?;
    teams
        .get(source)
        .copied()
        .or_else(|| entities.death_attribution(source)?.team)
        .or(held.flags.caster_team())
}

/// Post-death 3-second hero vision circle whose active radius follows Day/Night transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeathVision {
    pub side: Team,
    pub at: Vec2,
    pub day_radius: i32,
    pub night_radius: i32,
    pub until: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct DeathVisions(pub Vec<DeathVision>);

impl StateHash for DeathVisions {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.0.is_empty() {
            fnv.u8(0xE4);
            self.0.state_hash(fnv);
        }
    }
}

/// Active 0.5s True Sight aura linger entry for `(entity, side)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TrueSightLinger {
    pub entity: Entity,
    pub side: Team,
    pub until: u32,
    pub provider: Option<SlotId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct TrueSightLingers(pub Vec<TrueSightLinger>);

impl StateHash for TrueSightLingers {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.0.is_empty() {
            fnv.u8(0xE3);
            self.0.state_hash(fnv);
        }
    }
}

/// One thing that sees for a side: a unit, or a spot shown to it.
#[derive(Clone, Copy)]
struct Eye {
    from: Vec2,
    reach: Fixed,
    /// Whether it sees past height and trees.
    flying: bool,
    cone: Option<SightCone>,
    /// Where the lane ends that it watches from `from` on, `reach` to either side: an Aether Remnant's.
    lane_end: Option<Vec2>,
}

/// The eyes of each side, gathered when the side is first asked about, in buffers that are kept.
#[derive(Clone, Default)]
pub struct SideEyes {
    eyes: [Vec<Eye>; 4],
    gathered: [bool; 4],
}

impl SideEyes {
    fn of(&mut self, world: &World, team: Team) -> &[Eye] {
        let eyes = &mut self.eyes[team as usize];
        if !std::mem::replace(&mut self.gathered[team as usize], true) {
            eyes.clear();
            world.visit_eyes(team, |eye| {
                eyes.push(eye);
                false
            });
        }
        eyes
    }
}

thread_local! {
    /// The eyes lent by [`World::use_gathered_eyes`]. What a view is made of asks the world from many places, none of
    /// which knows of the view's buffers.
    static EYES_IN_USE: std::cell::Cell<Option<SideEyes>> = const { std::cell::Cell::new(None) };
}

/// Ends the use of gathered eyes as it goes, a panic included.
/// Borrows the [`World`] so it cannot be mutated while gathered eyes remain active.
pub struct EyesInUse<'a>(std::marker::PhantomData<&'a World>);

impl EyesInUse<'_> {
    /// The buffers, for the next view.
    pub fn give_back(self) -> SideEyes {
        EYES_IN_USE.take().unwrap_or_default()
    }
}

impl Drop for EyesInUse<'_> {
    fn drop(&mut self) {
        EYES_IN_USE.set(None);
    }
}

/// What working out sight reads and writes.
pub struct SightCx<'a> {
    pub pits: &'static [dotaoss_core::PitZone],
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
    pub scroll_sights: &'a OrdinarySources,
    /// Active FOW viewers (with optional True Sight radius, e.g. Gem of True Sight active scan).
    pub fow_viewers: &'a [FowViewer],
    /// Extra vision + True Sight sources: `(team, at, vision_radius, true_sight_radius, flying)`
    /// (dropped Gems on the ground and Wave D True Sight zones).
    pub remnant_sights: &'a [RemnantSight],
    pub extra_true_sights: &'a [DetectionSight],
    /// The tick being worked out, for which of that sight still shows.
    pub tick: u32,
    /// Active 0.5s True Sight aura linger timers, updated in place.
    pub true_sight_linger: &'a mut Vec<TrueSightLinger>,
    /// Where the answer goes.
    pub visibility: &'a mut Table<Visibility>,
    /// Reused buffers the tables are read into.
    pub sight: &'a mut SightScratch,
}

/// The scratch a pass of sight works in, kept between passes.
#[derive(Clone, Default)]
pub struct SightScratch {
    /// Pit volumes of the current map, applied to ground and flying sight.
    pub pits: &'static [dotaoss_core::PitZone],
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
    pub pass_shared: bool,
    lines: WorldSightLines,
    #[cfg(any(test, feature = "testing"))]
    verify_trace: bool,
}

#[derive(Clone, Default)]
struct WorldSightLines {
    inner: SightLines,
    #[cfg(any(test, feature = "testing"))]
    hits: usize,
}

impl WorldSightLines {
    #[inline]
    fn use_block(&mut self, block: &SightBlock) {
        self.inner.use_block(block);
    }

    #[inline]
    fn clear(&mut self, viewer: SightViewer, to: Vec2, block: &SightBlock) -> bool {
        let (clear, hit) = self
            .inner
            .clear_with_hit(viewer.from, viewer.tier, to, block);
        #[cfg(any(test, feature = "testing"))]
        if hit {
            self.hits += 1;
        }
        #[cfg(not(test))]
        let _ = hit;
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
    perched: bool,
    target_reveal: Visibility,
    target_detected: Visibility,
}

impl SightScratch {
    pub fn new() -> SightScratch {
        SightScratch::default()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn verify_fresh_trace(&mut self) {
        self.verify_trace = true;
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn cached_line_hits(&self) -> usize {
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
    cone: Option<SightCone>,
    true_sight: Fixed,
    bound: Fixed,
    kind: Option<UnitKind>,
    /// Whether ordinary sight misses it.
    hides: bool,
    true_sight_immune: bool,
    target_reveal: Visibility,
    target_detected: Visibility,
    /// Sides whose 0.5s True Sight aura linger currently covers this row.
    linger_detected: Visibility,
    /// Whether it flies, and sees past height and trees as a flyer does.
    flying: bool,
    /// Whether it is perched atop a tree, hidden from same-or-lower ground vision.
    perched: bool,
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
pub type RemnantSight = (Team, Vec2, Vec2, i32, i32);

/// One entity that can see: where from, how far, and how far true sight
/// reaches.
#[derive(Clone, Copy)]
struct SightViewer {
    side: Team,
    from: Vec2,
    vision: Fixed,
    cone: Option<SightCone>,
    true_sight: Fixed,
    tier: u8,
    /// Whether it sees past height and trees.
    flying: bool,
    /// Unit-only True Sight reveal in fog without lighting terrain FoW (`modifier_truesight_fow`).
    reveals_in_fog: bool,
    reveals_wards: bool,
    path_end: Option<Vec2>,
    /// The entity whose sight it is, for trusted audits that credit sources.
    origin: ViewerOrigin,
    /// The credited source it was as the pass gathered it, an audit's to read: a ward
    /// killed or a Watcher put out later in the tick keeps its credit for that pass.
    credit: Option<VisionCreditSource>,
    /// Seat credited for deward bounty if this viewer provides True Sight.
    provider: Option<SlotId>,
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
    fn within_range(self, at: Vec2, radius: Fixed) -> bool {
        self.path_end.map_or_else(
            || self.from.within(at, radius),
            |end| {
                dotaoss_core::segment_distance_squared(at, self.from, end) <= radius.squared_raw()
            },
        )
    }

    fn reaches(self, at: Vec2) -> bool {
        self.within_range(at, self.vision) && SightCone::permits(self.cone, self.from, at)
    }

    fn reaches_tier(self, at: Vec2, tier: u8, pits: &[dotaoss_core::PitZone]) -> bool {
        (self.flying || dotaoss_core::height_permits_sight(self.from, self.tier, at, tier))
            && self.reaches(at)
            && dotaoss_core::pit_sight_clear(pits, self.from, at)
    }

    fn reaches_row(
        self,
        at: Vec2,
        tier: u8,
        perched: bool,
        pits: &[dotaoss_core::PitZone],
    ) -> bool {
        let height_ok = if perched {
            self.flying || self.tier > tier
        } else {
            self.flying || dotaoss_core::height_permits_sight(self.from, self.tier, at, tier)
        };
        height_ok && self.reaches(at) && dotaoss_core::pit_sight_clear(pits, self.from, at)
    }

    fn sees_row_spot(
        self,
        team: Team,
        row: &SightRow,
        at: Vec2,
        cx: (&[dotaoss_core::PitZone], &SightBlock),
    ) -> bool {
        let (pits, sight_block) = cx;
        serves(self.side, team)
            && self.reaches_row(at, row.tier, row.perched, pits)
            && (self.flying || sight_block.clear(self.from, self.tier, at))
    }

    /// Whether its ordinary sight serves a side at a spot of a tier, over an open line.
    fn sees_spot(
        self,
        team: Team,
        at: Vec2,
        tier: u8,
        cx: (&[dotaoss_core::PitZone], &SightBlock),
    ) -> bool {
        let (pits, sight_block) = cx;
        serves(self.side, team)
            && self.reaches(at)
            && sight_block.spot_clear(self.from, self.tier, self.flying, at, tier, pits)
    }

    fn detects(self, team: Team, row: &SightRow, at: Vec2) -> bool {
        serves(self.side, team)
            && self.within_range(at, self.true_sight + row.bound)
            && (self.reveals_wards
                || row.kind.is_none_or(|kind| {
                    kind_def(kind).target_class != dotaoss_core::TargetClass::Ward
                }))
    }
}

impl SightRow {
    fn current(&self, at: Option<Vec2>, side: Option<Team>, stats: Option<&Stats>) -> bool {
        self.at == at
            && self.team == side
            && self.hides == stats.is_some_and(|stats| stats.hides)
            && self.true_sight_immune == stats.is_some_and(|stats| stats.true_sight_immune)
            && self.perched == stats.is_some_and(|stats| stats.tree_perched)
            && self.target_reveal == stats.map_or(Visibility::NONE, |stats| stats.target_reveal)
            && self.target_detected == stats.map_or(Visibility::NONE, |stats| stats.target_detected)
    }

    fn detected_by(&self, team: Team, at: Vec2, true_viewers: &[SightViewer]) -> bool {
        self.target_detected.by(team)
            || self.linger_detected.by(team)
            || true_viewers
                .iter()
                .any(|viewer| viewer.detects(team, self, at))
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
        &cx.scroll_sights.areas,
        cx.fow_viewers,
        cx.extra_true_sights,
        cx.remnant_sights,
        cx.ground,
    );
    sight.reset_rows();
    sight.pass_block = Some(cx.sight_block.clone());
    sight.trace(cx.sight_block);
    sight.apply_true_sight_and_linger(cx.true_sight_linger, cx.tick, cx.entities, cx.transform);
    for row in &mut sight.rows {
        hide_row(row, &sight.true_viewers);
    }
    #[cfg(any(test, feature = "testing"))]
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
            scroll_sights,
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
            // dotaoss_core::max_vision does not list.
            let farthest = Fixed::from_int(dotaoss_core::MAX_VISION);
            debug_assert!(
                stats.is_none_or(|s| s.vision <= farthest),
                "a unit sees farther than dotaoss_core::MAX_VISION: list its kind in max_vision"
            );
            debug_assert!(
                stats
                    .and_then(|s| s.vision_grant)
                    .is_none_or(|(_, radius)| radius <= farthest),
                "a vision grant sees farther than dotaoss_core::MAX_VISION"
            );
            let entity_kind = kind.get(entity).copied();
            sight.rows.push(SightRow {
                entity,
                team: team.get(entity).copied(),
                at,
                vision: stats.zip(at).map_or(Fixed::ZERO, |(s, at)| {
                    dotaoss_core::pit_vision(s.vision, s.pit_blind, at, pits)
                }),
                cone: scroll_sights.cones.get(&entity).copied(),
                true_sight: stats.map_or(Fixed::ZERO, |s| s.true_sight),
                bound: true_sight_bound(hull.get(entity)),
                kind: entity_kind,
                hides: stats.is_some_and(|s| s.hides),
                true_sight_immune: stats.is_some_and(|s| s.true_sight_immune),
                flying: stats.is_some_and(|s| s.flying_vision),
                perched: stats.is_some_and(|s| s.tree_perched),
                tier: at.map_or(0, |at| ground.tier(at)),
                seen: visibility.get(entity).copied(),
                grant: stats.and_then(|s| s.vision_grant),
                target_reveal: stats.map_or(Visibility::NONE, |s| s.target_reveal),
                target_detected: stats.map_or(Visibility::NONE, |s| s.target_detected),
                linger_detected: Visibility::NONE,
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
            entry.reveals_in_fog = viewer.radius == 0 && viewer.true_sight_radius > Fixed::ZERO;
            if viewer.radius > 0 {
                self.viewers.push(entry);
            }
            if viewer.true_sight_radius > Fixed::ZERO {
                self.true_viewers.push(entry);
            }
        }
        for &(side, at, vision_radius, true_sight_radius, flying, provider, reveals_wards) in
            extra_true_sights
        {
            let mut viewer = reveal(side, at, vision_radius, flying, ground);
            viewer.true_sight = Fixed::from_int(true_sight_radius);
            viewer.provider = provider;
            viewer.reveals_wards = reveals_wards;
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
            viewer.reveals_wards = false;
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
                for side in [Team::Radiant, Team::Dire, Team::Neutral, Team::Demo] {
                    if row.target_reveal.by(side) {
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
                cone: row.cone,
                true_sight: row.true_sight,
                tier: row.tier,
                flying: row.flying,
                reveals_in_fog: false,
                reveals_wards: true,
                path_end: None,
                origin: ViewerOrigin::Unit(row.entity),
                credit: None,
                provider: None,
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
                    cone: None,
                    true_sight: Fixed::ZERO,
                    tier: row.tier,
                    flying: false,
                    reveals_in_fog: false,
                    reveals_wards: true,
                    path_end: None,
                    origin: ViewerOrigin::Grant(row.entity),
                    credit: None,
                    provider: None,
                });
            }
        }
    }

    /// Whether a side's sight takes in a cell: one of its viewers reaches the
    /// cell's centre, from ground no lower, over an open line.
    pub fn sees_cell(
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
        #[cfg(any(test, feature = "testing"))]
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
        if matches!(team, Team::Radiant | Team::Dire)
            && row.kind.is_some_and(|kind| kind_def(kind).always_seen)
        {
            return true;
        }
        let Some(at) = row.at else {
            return false;
        };
        if row.true_sight_immune {
            return false;
        }
        if row.target_reveal.by(team) {
            return true;
        }
        if self.true_viewers.iter().any(|viewer| {
            viewer.reveals_in_fog
                && viewer.detects(team, row, at)
                && dotaoss_core::pit_sight_clear(self.pits, viewer.from, at)
        }) {
            return true;
        }
        let seen = self.viewers.iter().any(|viewer| {
            keep(viewer) && viewer.sees_row_spot(team, row, at, (self.pits, sight_block))
        });
        seen && (!row.hides || row.team.is_none() || row.detected_by(team, at, &self.true_viewers))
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
            for (side, cell) in [Team::Radiant, Team::Dire, Team::Neutral, Team::Demo]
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
                dotaoss_core::isqrt64(end.distance_squared(viewer.from))
            });
            let reach = i64::from(viewer.vision.raw).abs() + path;
            for index in self.spots.around(viewer.from, reach) {
                let row = &mut self.rows[index as usize];
                let (tier, perched) = (row.tier, row.perched);
                let (Some(at), Some(seen)) = (row.at, row.seen.as_mut()) else {
                    continue;
                };
                if (seen.by(viewer.side) && seen.by(Team::Neutral))
                    || !viewer.reaches_row(at, tier, perched, self.pits)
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

    /// Updates 0.5s True Sight aura linger timers and applies unit-only True Sight fog reveals.
    fn apply_true_sight_and_linger(
        &mut self,
        lingers: &mut Vec<TrueSightLinger>,
        tick: u32,
        entities: &EntityAllocator,
        transform: &Table<Transform>,
    ) {
        lingers.retain(|e| {
            e.until >= tick && entities.contains(e.entity) && transform.contains(e.entity)
        });
        for entry in lingers.iter() {
            if let Some(&idx) = self.row_at.get(entry.entity.index().0 as usize)
                && let Some(row) = self.rows.get_mut(idx as usize)
                && row.entity == entry.entity
                && !row.true_sight_immune
            {
                row.linger_detected.add(entry.side);
                row.linger_detected.add(Team::Neutral);
            }
        }
        let max_bound = self
            .rows
            .iter()
            .map(|r| i64::from(r.bound.raw))
            .max()
            .unwrap_or(0);
        let linger_until = tick.saturating_add(rules::AURA_LINGER_TICKS);
        for &viewer in &self.true_viewers {
            let path = viewer.path_end.map_or(0, |end| {
                dotaoss_core::isqrt64(end.distance_squared(viewer.from))
            });
            let reach = i64::from(viewer.true_sight.raw).abs() + path + max_bound;
            for index in self.spots.around(viewer.from, reach) {
                let row = &mut self.rows[index as usize];
                let (Some(at), Some(mut seen)) = (row.at, row.seen) else {
                    continue;
                };
                if row.true_sight_immune
                    || row.team == Some(viewer.side)
                    || !viewer.detects(viewer.side, row, at)
                {
                    continue;
                }
                row.linger_detected.add(viewer.side);
                row.linger_detected.add(Team::Neutral);
                if viewer.reveals_in_fog
                    && dotaoss_core::pit_sight_clear(self.pits, viewer.from, at)
                {
                    seen.add(viewer.side);
                    seen.add(Team::Neutral);
                    row.seen = Some(seen);
                }
                if let Some(existing) = lingers
                    .iter_mut()
                    .find(|e| e.entity == row.entity && e.side == viewer.side)
                {
                    existing.until = linger_until;
                    if viewer.provider.is_some() {
                        existing.provider = viewer.provider;
                    }
                } else {
                    lingers.push(TrueSightLinger {
                        entity: row.entity,
                        side: viewer.side,
                        until: linger_until,
                        provider: viewer.provider,
                    });
                }
            }
        }
        lingers.sort_unstable_by_key(|e| (e.entity.index().0, e.entity.generation(), e.side as u8));
    }

    #[cfg(any(test, feature = "testing"))]
    fn assert_fresh_trace(&self, block: &SightBlock) {
        for observed in &self.rows {
            let mut fresh = observed.clone();
            reset_row(&mut fresh);
            if let (Some(at), Some(mut seen)) = (fresh.at, fresh.seen) {
                for viewer in &self.viewers {
                    if viewer.reaches_row(at, fresh.tier, fresh.perched, self.pits)
                        && (viewer.flying || block.clear(viewer.from, viewer.tier, at))
                    {
                        seen.add(viewer.side);
                        seen.add(Team::Neutral);
                    }
                }
                if !fresh.true_sight_immune {
                    for viewer in &self.true_viewers {
                        if viewer.reveals_in_fog
                            && viewer.detects(viewer.side, &fresh, at)
                            && dotaoss_core::pit_sight_clear(self.pits, viewer.from, at)
                        {
                            seen.add(viewer.side);
                            seen.add(Team::Neutral);
                        }
                    }
                }
                fresh.seen = Some(seen);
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

/// Whether sharing sight shows a unit to both sides: one of them sees it, and it does not hide.
/// What hides is always seen by its own side, which must not give it away to the other.
fn sight_is_shared(seen: Visibility, hides: bool) -> bool {
    !hides && (seen.by(Team::Radiant) || seen.by(Team::Dire))
}

/// Shares sight between both sides: whatever one sees, the other sees, unless it hides.
fn share_sight(seen: &mut Visibility, hides: bool) {
    if sight_is_shared(*seen, hides) {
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
        for team in [Team::Radiant, Team::Dire, Team::Neutral, Team::Demo] {
            if team != side && already.by(team) && row.detected_by(team, at, true_viewers) {
                seen.add(team);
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
        cone: None,
        true_sight: Fixed::ZERO,
        tier: ground.tier(at),
        flying,
        reveals_in_fog: false,
        reveals_wards: true,
        path_end: None,
        origin: ViewerOrigin::Shown,
        credit: None,
        provider: None,
    }
}

/// Target bound radius added to True Sight aura checks (live Dota 7.42:
/// `dist(center, center) <= true_sight + target_bound`).
fn true_sight_bound(hull: Option<&Hull>) -> Fixed {
    hull.map_or(Fixed::ZERO, |h| h.bound)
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
    /// higher ground and trees): Sentry Ward placement vision.
    pub fn add_ground_fow_viewer(&mut self, side: Team, at: Vec2, radius: i32, ticks: u32) {
        self.push_fow_viewer(side, at, radius, Fixed::ZERO, ticks, false);
    }

    /// Gives a side dynamic post-death ground sight whose radius tracks Day/Night transitions.
    pub fn add_death_vision(
        &mut self,
        side: Team,
        at: Vec2,
        day_radius: i32,
        night_radius: i32,
        ticks: u32,
    ) {
        if self.death_visions.0.len() >= MAX_FOW_VIEWERS {
            self.death_visions.0.remove(0);
        }
        self.death_visions.0.push(DeathVision {
            side,
            at,
            day_radius,
            night_radius,
            until: self.tick + ticks,
        });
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
    pub fn expire_fow_viewers(&mut self) {
        let tick = self.tick;
        self.fow_viewers.retain(|viewer| viewer.until > tick);
        self.death_visions.0.retain(|dv| dv.until > tick);
        self.prune_gem_scans();
    }

    /// Credits True Sight viewers and refreshed linger timers to owning seats for deward bounty.
    pub fn credit_true_sight(&mut self) {
        let mut viewers = std::mem::take(&mut self.sight_scratch.true_viewers);
        for viewer in &mut viewers {
            if viewer.provider.is_none() {
                viewer.provider = match viewer.origin {
                    ViewerOrigin::Unit(u) => self.unit_true_sight_provider(u),
                    ViewerOrigin::Shown => self.fow_true_sight_provider(viewer),
                    ViewerOrigin::Grant(_) => None,
                };
            }
        }
        let fresh_until = self.tick.saturating_add(rules::AURA_LINGER_TICKS);
        for linger in &mut self.true_sight_lingers.0 {
            if linger.until == fresh_until
                && linger.provider.is_none()
                && let Some(row) = self.sight_scratch.row_of(linger.entity)
                && let Some(at) = row.at
            {
                linger.provider = viewers
                    .iter()
                    .find(|v| v.provider.is_some() && v.detects(linger.side, row, at))
                    .and_then(|v| v.provider);
            }
        }
        self.sight_scratch.true_viewers = viewers;
    }

    fn unit_true_sight_provider(&self, unit: Entity) -> Option<SlotId> {
        let source = self
            .modifiers
            .get(unit)
            .and_then(|mods| {
                mods.active()
                    .find(|held| held.kind == ModifierKind::TimedLife)
                    .and_then(|held| held.source)
            })
            .unwrap_or(unit);
        self.owner_seat_of(source)
    }

    fn fow_true_sight_provider(&self, viewer: &SightViewer) -> Option<SlotId> {
        self.item_detection
            .gem_scans
            .iter()
            .find(|(scan, _)| {
                scan.side == viewer.side
                    && scan.at == viewer.from
                    && scan.true_sight_radius == viewer.true_sight
                    && scan.until > self.tick
            })
            .map(|(_, owner)| *owner)
    }

    /// Unified True Sight provider lookup for Observer Ward deward credit (includes `+8u` ward
    /// bound, Sentry wards, held Gems, active Gem scans, Dust, ability True Sight, and 0.5s linger).
    pub fn ward_true_sight_provider(
        &self,
        ward: Entity,
        at: Vec2,
        killer_side: Team,
        killer: Option<Entity>,
    ) -> Option<Entity> {
        let bound = true_sight_bound(self.hull.get(ward));
        let graph = self.sight_scratch.true_viewers.iter().filter_map(|viewer| {
            let provider = viewer.provider?;
            (viewer.side == killer_side
                && viewer.path_end.is_none()
                && !viewer.reveals_in_fog
                && viewer.within_range(at, viewer.true_sight + bound))
            .then_some(provider)
        });
        let dust = self.modifiers.get(ward).into_iter().flat_map(|mods| {
            mods.active().filter_map(|held| {
                matches!(held.kind, ModifierKind::DustRevealed { .. })
                    .then_some(held.source)
                    .flatten()
                    .and_then(|src| self.owner_seat_of(src))
            })
        });
        let lingers = self.true_sight_lingers.0.iter().filter_map(|e| {
            (e.entity == ward && e.side == killer_side && e.until >= self.tick)
                .then_some(e.provider)
                .flatten()
        });
        let scanners = self.gem_scan_providers(killer_side, at, bound);
        graph
            .chain(dust)
            .chain(lingers)
            .chain(scanners)
            .filter_map(|slot| self.seat(slot))
            .filter(|seat| seat.team == killer_side)
            .filter_map(|seat| seat.unit)
            .min_by_key(|&provider| Some(provider) != killer)
    }
}

impl World {
    /// Shows the side a strike was aimed at a circle of [`rules::STRIKE_REVEAL_RADIUS`] around
    /// where the striker stands for [`rules::STRIKE_REVEAL_TICKS`], taking effect immediately on
    /// the launch tick without ground-to-flying escalation.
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
        exposure.0[theirs as usize] = Some(ExposureCell {
            at,
            until: tick + rules::STRIKE_REVEAL_TICKS - 1,
            flying: false,
        });
        self.exposure.insert(striker, exposure);
        let viewer = reveal(theirs, at, rules::STRIKE_REVEAL_RADIUS, false, &self.ground);
        self.sight_scratch.viewers.push(viewer);
        let pass_block = self
            .sight_scratch
            .pass_block
            .as_ref()
            .unwrap_or(&self.sight_block);
        let reach = i64::from(viewer.vision.raw).abs();
        let pits = self.sight_scratch.pits;
        let shared = self.sight_scratch.pass_shared;
        for index in self.sight_scratch.spots.around(viewer.from, reach) {
            let row = &mut self.sight_scratch.rows[index as usize];
            let (Some(row_at), Some(mut seen)) = (row.at, row.seen) else {
                continue;
            };
            if row.true_sight_immune
                || !viewer.reaches_row(row_at, row.tier, row.perched, pits)
                || !pass_block.clear(viewer.from, viewer.tier, row_at)
            {
                continue;
            }
            for team in [viewer.side, Team::Neutral] {
                if !row.hides
                    || row.team == Some(team)
                    || row.team.is_none()
                    || row.detected_by(team, row_at, &self.sight_scratch.true_viewers)
                {
                    seen.add(team);
                }
            }
            row.seen = Some(seen);
            if let Some(slot) = self.visibility.get_mut(row.entity) {
                *slot = seen;
                for side in [Team::Radiant, Team::Dire, Team::Neutral, Team::Demo] {
                    if row.target_reveal.by(side) {
                        slot.add(side);
                    }
                }
                if shared {
                    share_sight(slot, row.hides || row.true_sight_immune);
                }
            }
        }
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

    /// With `-allvision` on, each side sees whatever either side sees, as Dota's
    /// `AddFOWViewer(..., false)`: the fog is lifted, but what hides stays hidden from a side
    /// whose true sight does not reach it, though its own side always sees it.
    pub fn share_vision(&mut self) {
        for entity in self.entities.iter() {
            let hides = self.hides_from_shared_sight(entity);
            if let Some(seen) = self.visibility.get_mut(entity) {
                share_sight(seen, hides);
            }
        }
    }

    /// Whether a unit hides from the side that shared sight would show it to.
    fn hides_from_shared_sight(&self, entity: Entity) -> bool {
        self.stats
            .get(entity)
            .is_some_and(|stats| stats.hides || stats.true_sight_immune)
    }

    /// Whether `-allvision` shows `viewer` a unit that the sides in `seen` see, by the rule of
    /// [`World::share_vision`]. It changes nothing for the neutrals, who see by [`serves`].
    pub fn shared_sight_shows(&self, viewer: Team, target: Entity, seen: Visibility) -> bool {
        self.all_vision
            && viewer != Team::Neutral
            && sight_is_shared(seen, self.hides_from_shared_sight(target))
    }

    /// Ground sight from the same witnesses that authorize positions in a snapshot.
    pub fn sight_reaches_point(&self, viewer: Team, at: Vec2) -> bool {
        self.sight_scratch
            .reaches(viewer, at, self.ground.tier(at), &self.sight_block)
    }

    /// Whether `team` has true sight over a body of radius `bound` standing at `at`.
    pub fn true_sight_at(&self, team: Team, at: Vec2, bound: Fixed) -> bool {
        self.sight_scratch.true_viewers.iter().any(|viewer| {
            serves(viewer.side, team) && viewer.within_range(at, viewer.true_sight + bound)
        })
    }

    /// Whether a side sees a point on the map, worked out live from its
    /// viewers' ordinary sight and dynamic sight sources; with `-allvision` on, either side's.
    pub fn can_see_point(&self, team: Team, at: Vec2) -> bool {
        self.can_see_circle(team, at, 0)
    }

    /// Whether any part of the circle `(center, radius)` overlaps `team`'s live vision.
    pub fn can_see_circle(&self, team: Team, center: Vec2, radius: i32) -> bool {
        if self.fog_lifted() && team != Team::Neutral {
            return true;
        }
        if self.all_vision && team != Team::Neutral {
            return self.side_sees_circle(Team::Radiant, center, radius)
                || self.side_sees_circle(Team::Dire, center, radius);
        }
        self.side_sees_circle(team, center, radius)
    }

    /// Whether one side's own live sight overlaps `(center, radius)` (`radius == 0` for a point).
    fn side_sees_circle(&self, team: Team, center: Vec2, radius: i32) -> bool {
        let Some(mut eyes) = EYES_IN_USE.take() else {
            return self.visit_eyes(team, |eye| self.eye_sees(&eye, center, radius));
        };
        let seen = eyes
            .of(self, team)
            .iter()
            .any(|eye| self.eye_sees(eye, center, radius));
        debug_assert_eq!(
            seen,
            self.visit_eyes(team, |eye| self.eye_sees(&eye, center, radius)),
            "the eyes gathered for {team:?} are not those of this world as it stands"
        );
        EYES_IN_USE.set(Some(eyes));
        seen
    }

    /// Whether any part of the circle `(center, radius)` lies in sight of one eye.
    fn eye_sees(&self, eye: &Eye, center: Vec2, radius: i32) -> bool {
        let pits = self.map.boss_zones;
        if let Some(end) = eye.lane_end {
            let reach = i128::from(eye.reach.raw) + (i128::from(radius.max(0)) << Fixed::FRAC_BITS);
            return dotaoss_core::pit_sight_clear(pits, eye.from, center)
                && i128::from(dotaoss_core::segment_distance_squared(
                    center, eye.from, end,
                )) <= reach * reach;
        }
        let Some(probe) = dotaoss_core::circle_sight_probe(eye.from, eye.reach, center, radius)
        else {
            return false;
        };
        if !SightCone::permits(eye.cone, eye.from, probe)
            || !dotaoss_core::pit_sight_clear(pits, eye.from, probe)
        {
            return false;
        }
        if eye.flying {
            return true;
        }
        let tier = self.ground.tier(eye.from);
        tier >= self.ground.tier(probe) && self.sight_block.clear(eye.from, tier, probe)
    }

    /// Visits everything that sees for a side as the world stands, until `visit` says that it has seen enough.
    fn visit_eyes(&self, team: Team, mut visit: impl FnMut(Eye) -> bool) -> bool {
        let circle = |from, radius, flying| Eye {
            from,
            reach: rules::units(radius),
            flying,
            cone: None,
            lane_end: None,
        };
        self.entities
            .iter()
            .filter_map(|entity| self.eye_of(entity, team))
            .any(&mut visit)
            || self
                .exposure
                .iter()
                .filter(|&(entity, _)| self.entities.contains(entity))
                .filter_map(|(_, Exposure(cells))| cells[team as usize])
                .filter(|cell| self.tick <= cell.until)
                .any(|cell| visit(circle(cell.at, rules::STRIKE_REVEAL_RADIUS, cell.flying)))
            || self
                .fow_viewers
                .iter()
                .filter(|viewer| viewer.side == team && viewer.until > self.tick)
                .any(|viewer| visit(circle(viewer.at, viewer.radius, viewer.flying)))
            || self.visit_ordinary_sights(|side, from, radius, flying| {
                side == team && visit(circle(from, radius, flying))
            })
            || self.visit_detection_sights(|(side, from, radius, _, flying, _, _)| {
                side == team && visit(circle(from, radius, flying))
            })
            || self
                .aether_remnant_sights()
                .filter(|&(side, ..)| side == team)
                .any(|(_, from, end, radius, _)| {
                    visit(Eye {
                        lane_end: Some(end),
                        ..circle(from, radius, true)
                    })
                })
    }

    /// What a unit sees for a side: for its own all that it sees, for another what it grants that one.
    fn eye_of(&self, entity: Entity, team: Team) -> Option<Eye> {
        let (from, stats) = (self.pos(entity)?, self.stats.get(entity)?);
        if self.team.get(entity) == Some(&team) {
            let pits = self.map.boss_zones;
            let facing = self.transform.get(entity)?.facing;
            return Some(Eye {
                from,
                reach: dotaoss_core::pit_vision(stats.vision, stats.pit_blind, from, pits),
                flying: stats.flying_vision,
                cone: sources::sight_cone(facing, self.modifiers.get(entity)),
                lane_end: None,
            });
        }
        let (_, reach) = stats.vision_grant.filter(|&(side, _)| side == team)?;
        Some(Eye {
            from,
            reach,
            flying: false,
            cone: None,
            lane_end: None,
        })
    }

    /// Has each side's eyes gathered but once for every question this thread asks about points and circles, until the
    /// guard is given back. Only for as long as nothing changes the world: a view asks hundreds of questions about the
    /// world at one moment.
    pub fn use_gathered_eyes(&self, mut buffers: SideEyes) -> EyesInUse<'_> {
        buffers.gathered = [false; 4];
        EYES_IN_USE.set(Some(buffers));
        EyesInUse(std::marker::PhantomData)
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

    /// Whether `team`'s view shows `entity` as a unit (optically visible and not hidden
    /// behind a non-unit disguise such as open-ground Mischief or Transfiguration).
    ///
    /// Unified visibility predicate shared by unit projection ([`World::carried`]), event
    /// audience ([`World::sees_now`]), and order target admission ([`World::seen_by`]).
    pub fn shows_unit(&self, team: Team, entity: Entity) -> bool {
        self.shows(team, entity) && !self.mischief_hides_unit(Some(team), entity)
    }

    /// [`World::shows`] with the match's end lifting the fog or not.
    fn shows_in(&self, team: Team, entity: Entity, lifted: bool) -> bool {
        let side = self.team.get(entity).copied();
        let stats = self.stats.get(entity);
        if self.specialist_substituted(entity)
            || !self.snapshot_revealed(entity)
            || (side != Some(team)
                && (self.druid_spirit_stored(entity)
                    || (stats.is_some_and(|stats| stats.hidden_body)
                        && !self.has_effect(entity, dotaoss_proto::EffectId::WAVEFORM))))
        {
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
        let sight = &self.sight_scratch;
        let seen = if sight
            .row_of(entity)
            .is_some_and(|row| row.current(at, side, stats))
        {
            seen.by(team)
        } else {
            sight
                .judged
                .get(entity.index().0 as usize)
                .copied()
                .flatten()
                .filter(|judged| {
                    judged.entity == entity
                        && judged.at == at
                        && judged.team == side
                        && judged.hides == stats.is_some_and(|stats| stats.hides)
                        && judged.true_sight_immune
                            == stats.is_some_and(|stats| stats.true_sight_immune)
                        && judged.perched == stats.is_some_and(|stats| stats.tree_perched)
                        && judged.target_reveal
                            == stats.map_or(Visibility::NONE, |s| s.target_reveal)
                        && judged.target_detected
                            == stats.map_or(Visibility::NONE, |s| s.target_detected)
                })
                .map_or_else(
                    || self.judge(entity, at, side).by(team),
                    |judged| judged.seen.by(team),
                )
        };
        seen || self.pike_reveals(team, entity)
    }

    /// The sides that see an entity standing at `at`, judged against the
    /// eyes of the last pass, see [`World::shows`].
    fn judge(&self, entity: Entity, at: Option<Vec2>, side: Option<Team>) -> Visibility {
        self.judge_row(&self.judged_row(entity, at, side))
    }

    /// The sides that see a judged row, see [`World::judge`].
    fn judge_row(&self, row: &SightRow) -> Visibility {
        let mut seen = Visibility::NONE;
        for team in [Team::Radiant, Team::Dire, Team::Neutral, Team::Demo] {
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
        let mut linger_detected = Visibility::NONE;
        for entry in &self.true_sight_lingers.0 {
            if entry.entity == entity && entry.until >= self.tick {
                linger_detected.add(entry.side);
                linger_detected.add(Team::Neutral);
            }
        }
        SightRow {
            entity,
            team: side,
            at,
            vision: Fixed::ZERO,
            cone: None,
            true_sight: Fixed::ZERO,
            bound: true_sight_bound(self.hull.get(entity)),
            kind: entity_kind,
            hides: stats.is_some_and(|stats| stats.hides),
            true_sight_immune: stats.is_some_and(|stats| stats.true_sight_immune),
            flying: stats.is_some_and(|stats| stats.flying_vision),
            perched: stats.is_some_and(|stats| stats.tree_perched),
            tier: at.map_or(0, |at| self.ground.tier(at)),
            seen: None,
            grant: None,
            target_reveal: stats.map_or(Visibility::NONE, |s| s.target_reveal),
            target_detected: stats.map_or(Visibility::NONE, |s| s.target_detected),
            linger_detected,
        }
    }

    /// Judges once every entity that moved or came into the world since the
    /// tick's pass of sight, for the views and the orders given on them.
    pub fn judge_what_moved(&mut self) {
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
                .is_some_and(|row| row.current(at, side, self.stats.get(entity)));
            if unmoved {
                continue;
            }
            self.judge_into(&mut judged, entity, at, side);
        }
        self.sight_scratch.judged = judged;
        self.sight_scratch.judged_block = Some((*self.sight_block).clone());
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
            perched: row.perched,
            target_reveal: row.target_reveal,
            target_detected: row.target_detected,
        });
    }

    /// Judges, as the tick's walk begins, every entity whose row of the last
    /// pass no longer holds: one moved since (blinked, teleported, carried)
    /// or come into the world, and one that hides now where it did not or no
    /// longer does. See [`World::seen_as_the_walk_began`].
    pub fn judge_before_the_walk(&mut self) {
        let mut judged = std::mem::take(&mut self.sight_scratch.walk_start);
        judged.clear();
        for entity in self.entities.iter() {
            if self.visibility.get(entity).is_none() {
                continue;
            }
            let at = self.pos(entity);
            let side = self.team.get(entity).copied();
            let stats = self.stats.get(entity);
            let holds = self
                .sight_scratch
                .row_of(entity)
                .is_some_and(|row| row.current(at, side, stats));
            if holds {
                continue;
            }
            self.judge_into(&mut judged, entity, at, side);
        }
        self.sight_scratch.walk_start = judged;
    }

    /// Forgets what was judged as the walk began, once it is over.
    pub fn end_the_walk(&mut self) {
        self.sight_scratch.walk_start.clear();
    }

    /// Whether a side saw an entity as the tick's walk began: as the last
    /// pass found it, or as it was judged then if it changed since.
    pub fn seen_as_the_walk_began(&self, team: Team, entity: Entity) -> bool {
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

    /// Whether a side that saw an entity at the last pass sees it where it stands now: as the
    /// pass found it if nothing of it changed since, as the sight judges it now if it was moved
    /// or changed (blinked, teleported, carried, faded).
    pub fn seen_where_it_stands(&self, team: Team, entity: Entity) -> bool {
        let at = self.pos(entity);
        let side = self.team.get(entity).copied();
        let stats = self.stats.get(entity);
        let holds = self
            .sight_scratch
            .row_of(entity)
            .is_some_and(|row| row.current(at, side, stats));
        if holds || self.visibility.get(entity).is_none() {
            return self.can_see(team, entity);
        }
        self.judge_row(&self.judged_row(entity, at, side)).by(team)
            || self.trance_reveals(team, entity)
            || (self.fog_lifted() && team != Team::Neutral)
    }

    /// Where the last sight pass showed a side an entity: the spot it stood
    /// on then, while that side saw it there.
    pub fn seen_at_last_pass(&self, team: Team, entity: Entity) -> Option<Vec2> {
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
        self.snapshot_revealed(entity)
            && (self
                .visibility
                .get(entity)
                .is_some_and(|seen| seen.by(team) || (self.fog_lifted() && team != Team::Neutral))
                || self.pike_reveals(team, entity))
    }

    /// Whether the match's end has lifted the fog: once a side has won, both sides see
    /// everything, as Dota's end shows every player the whole map. A draw lifts nothing.
    pub fn fog_lifted(&self) -> bool {
        matches!(self.winner, Some(Team::Radiant | Team::Dire))
    }

    /// Whether a side sees a unit as something befalls it: what its view
    /// would show of it now, see [`World::shows_unit`]. A unit gone from the
    /// world is known to its own side alone.
    pub fn sees_now(&self, team: Team, entity: Entity) -> bool {
        self.snapshot_revealed(entity)
            && dotaoss_core::disclosure::knows_unit_event(
                team,
                self.team.get(entity).copied(),
                self.team.get(entity) != Some(&team) && self.shows_unit(team, entity),
            )
    }

    /// Side-aware visibility query for combat, targeting, and projectile disjoint checks.
    #[must_use]
    pub fn target_visible_to_side(&self, target: Entity, viewer: Team) -> bool {
        if self.specialist_substituted(target) || !self.snapshot_revealed(target) {
            return false;
        }
        if self.team.get(target) == Some(&viewer) {
            return true;
        }
        if self
            .stats
            .get(target)
            .is_some_and(|stats| stats.hidden_body)
            && !self.has_effect(target, dotaoss_proto::EffectId::WAVEFORM)
        {
            return false;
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
        let live = if self
            .sight_scratch
            .row_of(target)
            .is_some_and(|row| row.current(at, side, self.stats.get(target)))
        {
            *seen
        } else {
            self.judge(target, at, side)
        };
        if self.pike_reveals(viewer, target) {
            return true;
        }
        live.by(viewer) || self.shared_sight_shows(viewer, target, live)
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

    /// A scene may name a body only while it is seen as a unit.
    pub fn scene_actor_audience(&self, unit: Entity) -> EventVisibility {
        let told = |team| self.sees_now(team, unit) && !self.mischief_disguises(Some(team), unit);
        EventVisibility::of(told(Team::Radiant), told(Team::Dire))
    }

    /// Who may be told which unit dealt something: its own side and each
    /// side that sees it, or what it is hidden inside, as it happens. Everyone when no unit dealt it,
    /// when a dead seated hero's lingering spell deals damage, or while Dawnbreaker is up in her
    /// Solar Guardian, whose light all see. For a hidden-body caster acting at a spot (Puck's
    /// Phase Shift, Ember Spirit's Activate Fire Remnant dash, Sleight of Fist, or Storm Spirit's
    /// Ball Lightning), each side that sees the spot may name it. For a despawned non-seat unit,
    /// only the sides that saw it when it despawned may name it.
    pub fn who_may_name(&self, dealer: Option<Entity>) -> EventVisibility {
        let Some(dealer) = dealer else {
            return EventVisibility::Everyone;
        };
        if (!self.alive(dealer) && self.seat_of(dealer).is_some())
            || self.has_effect(dealer, dotaoss_proto::EffectId::SOLAR_GUARDIAN_AIR)
        {
            return EventVisibility::Everyone;
        }
        if (self.has_effect(dealer, dotaoss_proto::EffectId::PHASE_SHIFT)
            || self.has_effect(dealer, dotaoss_proto::EffectId::FIRE_REMNANT_DASH)
            || self.has_effect(dealer, dotaoss_proto::EffectId::SLEIGHT_OF_FIST_CASTER)
            || self.has_effect(dealer, dotaoss_proto::EffectId::BALL_LIGHTNING))
            && let (Some(at), Some(&side)) = (self.pos(dealer), self.team.get(dealer))
        {
            return self.who_sees_spot(at, side);
        }
        if !self.alive(dealer)
            && let Some(credit) = self.entities.death_attribution(dealer)
        {
            return EventVisibility::of(credit.seen_by_radiant, credit.seen_by_dire);
        }
        self.who_sees_actor_action(self.stands_in_for(dealer).unwrap_or(dealer))
    }
}
