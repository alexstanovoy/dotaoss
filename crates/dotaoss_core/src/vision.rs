//! Shared cached vision engine for simulation, replay projection, clients, and converters.
//!
//! [`SightMap`] holds static terrain tiers, fog-blocker walls, and boss pit volumes for a map.
//! [`SightCache`] maintains the 32K direct-mapped [`SightLines`] raycast cache and incrementally
//! updated forest [`SightBlock`]. [`Sight::compute_into`] prepares per-team viewers into reusable
//! buffers with zero steady-state heap allocations.

use std::fmt;
use std::sync::{Arc, OnceLock};

use dotaoss_proto::{
    EntityId, EventKind, Fixed, ItemId, MapId, MatchRules, PlantedTreeView, RulePreset,
    StatusFlags, Team, TetherSpan, Tick, UnitKind, UnitView, Vec2, WorldView,
};

use crate::match_info::{MatchGeometry, cell_xy};
use crate::{CellGrid, MapDef, PitZone, SightBlock, SightCone, cell_tier, rules};

/// Number of 64-bit words needed to store one visibility bit per map cell.
pub const LIT_WORDS: usize = rules::GRID_CELLS * rules::GRID_CELLS / 64;

/// Visibility ray endpoints for [`SightLines`].
///
/// Visibility clips depend on exact endpoints and viewer elevation tier. Range, detection,
/// and hiding can change while a line stays the same and are checked on every pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SightLine {
    pub from: Vec2,
    pub to: Vec2,
    pub tier: u8,
}

impl SightLine {
    /// Take the top 15 bits (`>> (64 - log2(CAPACITY))`) after avalanching so high-bit fields
    /// (`from.y`, `to.y` in bits 32..64) spread evenly across all 32K slots.
    #[inline]
    const fn slot(self) -> usize {
        let a = (self.from.x.raw as u32 as u64) | ((self.from.y.raw as u32 as u64) << 32);
        let b = (self.to.x.raw as u32 as u64) | ((self.to.y.raw as u32 as u64) << 32);
        let mut mixed = a.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ b.wrapping_mul(0xBF58_476D_1CE4_E5B9)
            ^ (self.tier as u64);
        mixed ^= mixed >> 30;
        mixed = mixed.wrapping_mul(0x94D0_49BB_1331_11EB);
        (mixed >> SightLines::SHIFT) as usize
    }
}

/// 32K direct-mapped deterministic raycast cache shared by the simulation and replay vision.
///
/// Direct-mapped so moving targets never grow the cache, and invalidated automatically whenever
/// the underlying [`SightBlock`] floor changes.
#[derive(Clone, Default)]
pub struct SightLines {
    block: Option<SightBlock>,
    entries: Vec<Option<(SightLine, bool)>>,
}

impl fmt::Debug for SightLines {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SightLines")
            .field("allocated", &!self.entries.is_empty())
            .finish()
    }
}

impl SightLines {
    /// Fixed slot count of the direct-mapped raycast cache.
    pub const CAPACITY: usize = 1 << 15;
    const SHIFT: u32 = 64 - Self::CAPACITY.trailing_zeros();

    #[cold]
    #[inline(never)]
    fn allocate(&mut self) {
        self.entries.resize(Self::CAPACITY, None);
    }

    /// Ensure the cache corresponds to `block`'s immutable floor layout, clearing cached entries
    /// only when a tree or wall changed.
    #[inline]
    pub fn use_block(&mut self, block: &SightBlock) {
        if self
            .block
            .as_ref()
            .is_none_or(|old| !old.same_layout(block))
        {
            self.block = Some(block.clone());
            self.entries.fill(None);
        }
    }

    /// Cached ground-sight line check matching [`SightBlock::clear`].
    #[inline]
    pub fn clear(&mut self, from: Vec2, tier: u8, to: Vec2, block: &SightBlock) -> bool {
        self.clear_with_hit(from, tier, to, block).0
    }

    /// Like [`Self::clear`], also returning whether the answer came from the cache.
    #[inline]
    pub fn clear_with_hit(
        &mut self,
        from: Vec2,
        tier: u8,
        to: Vec2,
        block: &SightBlock,
    ) -> (bool, bool) {
        debug_assert!(
            self.block
                .as_ref()
                .is_some_and(|cached| cached.same_layout(block)),
            "SightLines::use_block must be called with the active SightBlock before clear"
        );
        if self.entries.is_empty() {
            self.allocate();
        }
        let line = SightLine { from, to, tier };
        let index = line.slot();
        let slot = &mut self.entries[index];
        if let Some((cached, clear)) = *slot
            && cached == line
        {
            return (clear, true);
        }
        let clear = block.clear(line.from, line.tier, line.to);
        *slot = Some((line, clear));
        (clear, false)
    }
}

/// Why static sight map construction or frame computation failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SightError {
    UnsupportedMap(MapId),
    InvalidGridSize { actual: u32, expected: usize },
    TooManyFelledTrees { actual: usize, limit: usize },
    TooManyPlantedTrees { actual: usize, limit: usize },
}

impl fmt::Display for SightError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::UnsupportedMap(map) => write!(f, "unsupported map id {}", map.0),
            Self::InvalidGridSize { actual, expected } => {
                write!(f, "terrain axis {actual} does not match grid {expected}")
            }
            Self::TooManyFelledTrees { actual, limit } => {
                write!(f, "felled_trees has {actual} entries; limit is {limit}")
            }
            Self::TooManyPlantedTrees { actual, limit } => {
                write!(f, "planted_trees has {actual} entries; limit is {limit}")
            }
        }
    }
}

impl std::error::Error for SightError {}

/// Static terrain tiers, fog-blocker walls, starting trees, and boss pit volumes for one map.
#[derive(Clone, Debug)]
pub struct SightMap {
    map: MapId,
    pits: &'static [PitZone],
    terrain: SightBlock,
    cells: Arc<[u8]>,
    terrain_cells: u32,
    trees: Arc<[Vec2]>,
    rules: MatchRules,
    schedule: rules::MatchSchedule,
}

impl SightMap {
    /// Look up the embedded static [`SightMap`] for a validated [`MapId`].
    pub fn of(map: MapId) -> Option<&'static SightMap> {
        if map == crate::DOTA_ID {
            Some(dota_sight_map())
        } else if map == crate::DEMO_ID {
            Some(demo_sight_map())
        } else {
            None
        }
    }

    /// Build a [`SightMap`] from a validated [`MatchGeometry`] opener.
    pub fn from_geometry(geometry: &MatchGeometry) -> Result<Self, SightError> {
        if geometry.terrain_cells() as usize != rules::GRID_CELLS {
            return Err(SightError::InvalidGridSize {
                actual: geometry.terrain_cells(),
                expected: rules::GRID_CELLS,
            });
        }
        let map_def = crate::validate_map_id(geometry.map())
            .map_err(|_| SightError::UnsupportedMap(geometry.map()))?;
        let mut walls = CellGrid::open();
        for &(x, y) in geometry.opaque_cells() {
            walls.close_cell(usize::from(x), usize::from(y));
        }
        let terrain = SightBlock::of_terrain(&|at| geometry.ground_tier(at), &walls);
        Ok(Self {
            map: geometry.map(),
            pits: map_def.boss_zones,
            terrain,
            cells: Arc::from(geometry.terrain()),
            terrain_cells: geometry.terrain_cells(),
            trees: Arc::from(geometry.trees()),
            rules: *geometry.rules(),
            schedule: geometry.schedule(),
        })
    }

    /// Build a [`SightMap`] of `map` over other ground and trees than the embedded ones, such as those an earlier build
    /// of the game had.
    pub fn from_terrain(
        map: MapId,
        preset: RulePreset,
        ground: &crate::map::Terrain,
    ) -> Option<Self> {
        let map_def = crate::validate_map_id(map).ok()?;
        let walls = ground.fow_walls();
        let terrain = SightBlock::of_terrain(&|at| ground.tier(at), &walls);
        let match_rules = crate::rules_for(map, preset);
        let schedule =
            rules::MatchSchedule::new(&match_rules, dotaoss_proto::TickRate::DOTA).ok()?;
        Some(Self {
            map,
            pits: map_def.boss_zones,
            terrain,
            cells: Arc::from(ground.cells.as_ref()),
            terrain_cells: rules::GRID_CELLS as u32,
            trees: Arc::from(ground.tree_positions()),
            rules: match_rules,
            schedule,
        })
    }

    fn from_embedded(map: MapId, preset: RulePreset) -> Option<Self> {
        Self::from_terrain(map, preset, crate::Terrain::of(map)?)
    }

    #[inline]
    pub const fn map(&self) -> MapId {
        self.map
    }

    #[inline]
    pub const fn pits(&self) -> &'static [PitZone] {
        self.pits
    }

    #[inline]
    pub const fn terrain_block(&self) -> &SightBlock {
        &self.terrain
    }

    #[inline]
    pub fn tier(&self, at: Vec2) -> u8 {
        tier_at(&self.cells, self.terrain_cells as usize, at)
    }

    #[inline]
    pub fn trees(&self) -> &[Vec2] {
        &self.trees
    }

    #[inline]
    pub const fn rules(&self) -> &MatchRules {
        &self.rules
    }

    #[inline]
    pub const fn schedule(&self) -> rules::MatchSchedule {
        self.schedule
    }
}

fn dota_sight_map() -> &'static SightMap {
    static MAP: OnceLock<SightMap> = OnceLock::new();
    MAP.get_or_init(|| {
        SightMap::from_embedded(crate::DOTA_ID, RulePreset::Default)
            .expect("embedded dota map is valid")
    })
}

fn demo_sight_map() -> &'static SightMap {
    static MAP: OnceLock<SightMap> = OnceLock::new();
    MAP.get_or_init(|| {
        SightMap::from_embedded(crate::DEMO_ID, RulePreset::HeroDemo)
            .expect("embedded demo map is valid")
    })
}

#[inline]
fn tier_at(cells: &[u8], axis: usize, at: Vec2) -> u8 {
    cell_xy(axis, at)
        .and_then(|(x, y)| cells.get(y * axis + x))
        .map_or(0, |&cell| cell_tier(cell))
}

/// Non-unit ordinary sight circle (e.g. a dormant Essence Distiller bottle on the ground).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtraSight {
    pub team: Team,
    pub at: Vec2,
    pub radius: i32,
    pub flying: bool,
}

const MAX_GROUND_DISTILLERS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GroundDistillerSight {
    team: Team,
    at: Vec2,
    ticks_left: u32,
    latched: bool,
    latch_range: i32,
    latch_vision: i32,
    linger_ticks: u32,
    last_tick: u32,
}

/// Stateful tracker for dormant Essence Distiller ground bottles reconstructed from recorded
/// `EventKind::ItemUsed` events (zero wire or `SideFacts` change).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroundDistillerTracker {
    bottles: Vec<GroundDistillerSight>,
}

impl GroundDistillerTracker {
    pub fn clear(&mut self) {
        self.bottles.clear();
    }

    pub fn observe_events(
        &mut self,
        events: &[EventKind],
        tick: u32,
        mut team_of: impl FnMut(EntityId) -> Option<Team>,
    ) {
        let Some(spec) =
            crate::item_def(ItemId::ESSENCE_DISTILLER).and_then(|def| match def.effect {
                crate::UseSpec::SoulRelease(spec)
                    if spec.ground_duration_ticks > 0 && spec.latch_vision > 0 =>
                {
                    Some(spec)
                }
                _ => None,
            })
        else {
            return;
        };
        for event in events {
            let EventKind::ItemUsed {
                caster: Some(caster),
                item: ItemId::ESSENCE_DISTILLER,
                at: Some(spot),
                target: None,
            } = *event
            else {
                continue;
            };
            let Some(team) = team_of(caster) else {
                continue;
            };
            if self.bottles.len() >= MAX_GROUND_DISTILLERS {
                self.bottles.remove(0);
            }
            self.bottles.push(GroundDistillerSight {
                team,
                at: crate::clamp_to_map(spot),
                ticks_left: spec.ground_duration_ticks,
                latched: false,
                latch_range: spec.latch_range,
                latch_vision: spec.latch_vision,
                linger_ticks: spec.linger_vision_ticks,
                last_tick: tick,
            });
        }
    }

    pub fn advance(&mut self, raw: &WorldView, is_illusion: impl Fn(&UnitView) -> bool) {
        self.bottles.retain_mut(|bottle| {
            let Some(delta) = raw.tick.index().checked_sub(bottle.last_tick) else {
                return false;
            };
            bottle.last_tick = raw.tick.index();
            if delta == 0 {
                return bottle.ticks_left > 0;
            }
            if delta > 1 && !bottle.latched {
                return false;
            }
            bottle.ticks_left = bottle.ticks_left.saturating_sub(delta);
            if bottle.ticks_left == 0 {
                return false;
            }
            if !bottle.latched {
                let reach = rules::units(bottle.latch_range);
                let latched = raw.units.iter().any(|u| {
                    u.team == bottle.team.enemy()
                        && u.kind == UnitKind::Hero
                        && !is_illusion(u)
                        && u.hp > 0
                        && u.has_world_body()
                        && u.statuses.bits & (StatusFlags::INVULNERABLE | StatusFlags::OUT_OF_GAME)
                            == 0
                        && u.pos.within(bottle.at, reach)
                });
                if latched {
                    bottle.latched = true;
                    bottle.ticks_left = bottle.linger_ticks;
                }
            }
            bottle.ticks_left > 0
        });
    }

    pub fn extra_sights(&self) -> Vec<ExtraSight> {
        self.bottles
            .iter()
            .filter(|bottle| bottle.ticks_left > 0 && bottle.latch_vision > 0)
            .map(|bottle| ExtraSight {
                team: bottle.team,
                at: bottle.at,
                radius: bottle.latch_vision,
                flying: false,
            })
            .collect()
    }
}

/// Inputs required to compute one tick's [`Sight`] via [`Sight::compute_into`].
#[derive(Clone, Copy, Debug)]
pub struct VisionFrame<'a> {
    pub units: &'a [UnitView],
    pub felled_trees: &'a [u32],
    pub planted_trees: &'a [PlantedTreeView],
    pub all_vision: bool,
    pub extra_sights: &'a [ExtraSight],
}

impl<'a> VisionFrame<'a> {
    /// Borrow vision inputs directly from an authoritative or received [`WorldView`].
    pub fn from_view(view: &'a WorldView) -> Self {
        Self {
            units: &view.units,
            felled_trees: &view.felled_trees,
            planted_trees: &view.planted_trees,
            all_vision: view.cheats.is_some_and(|c| c.all_vision),
            extra_sights: &[],
        }
    }

    /// Attach non-unit temporary sight circles (e.g. dormant Essence Distiller ground bottles).
    #[must_use]
    pub const fn with_extra_sights(mut self, extra_sights: &'a [ExtraSight]) -> Self {
        self.extra_sights = extra_sights;
        self
    }
}

#[derive(Clone, Debug)]
struct CachedForest {
    terrain: SightBlock,
    block: SightBlock,
    felled: Vec<u32>,
    planted: Vec<Vec2>,
    down: Vec<bool>,
    old_down: Vec<bool>,
    changed_rooted: Vec<Vec2>,
    changed_planted: Vec<Vec2>,
}

/// Reusable vision cache holding the 32K direct-mapped [`SightLines`] raycast cache and
/// dirty-checked incremental [`SightBlock`] forest state.
#[derive(Clone, Debug, Default)]
pub struct SightCache {
    lines: SightLines,
    forest: Option<CachedForest>,
}

impl SightCache {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn block(&self) -> Option<&SightBlock> {
        self.forest.as_ref().map(|forest| &forest.block)
    }

    /// Ensure the cached [`SightBlock`] matches `felled` and `planted` over `map`, using
    /// incremental [`SightBlock::relay_trees`] when at most 32 trees changed and performing zero
    /// work when the forest is unchanged.
    pub fn refresh_block(
        &mut self,
        map: &SightMap,
        felled: &[u32],
        planted: &[PlantedTreeView],
    ) -> Result<&SightBlock, SightError> {
        if felled.len() > dotaoss_proto::limits::MAX_STATIC_TREES {
            return Err(SightError::TooManyFelledTrees {
                actual: felled.len(),
                limit: dotaoss_proto::limits::MAX_STATIC_TREES,
            });
        }
        if planted.len() > dotaoss_proto::limits::MAX_PLANTED_TREES {
            return Err(SightError::TooManyPlantedTrees {
                actual: planted.len(),
                limit: dotaoss_proto::limits::MAX_PLANTED_TREES,
            });
        }
        let reuse = self
            .forest
            .as_ref()
            .is_some_and(|cached| cached.terrain.same_layout(&map.terrain));
        let cached = if reuse {
            let cached = match self.forest.as_mut() {
                Some(cached) => cached,
                None => return Err(SightError::UnsupportedMap(map.map)),
            };
            let same_planted = cached.planted.len() == planted.len()
                && cached
                    .planted
                    .iter()
                    .zip(planted)
                    .all(|(&pos, tree)| pos == tree.pos);
            if cached.felled != felled || !same_planted {
                update_cached_forest(cached, map, felled, planted);
            }
            cached
        } else {
            let mut down = vec![false; map.trees.len()];
            for &index in felled {
                if let Some(slot) = down.get_mut(index as usize) {
                    *slot = true;
                }
            }
            let standing = map
                .trees
                .iter()
                .zip(&down)
                .filter(|(_, is_down)| !**is_down)
                .map(|(at, _)| *at);
            let block = map.terrain.with_trees(
                &|at| map.tier(at),
                standing,
                planted.iter().map(|tree| tree.pos),
            );
            self.forest.insert(CachedForest {
                terrain: map.terrain.clone(),
                block,
                felled: felled.to_vec(),
                planted: planted.iter().map(|tree| tree.pos).collect(),
                down,
                old_down: vec![false; map.trees.len()],
                changed_rooted: Vec::new(),
                changed_planted: Vec::new(),
            })
        };
        self.lines.use_block(&cached.block);
        Ok(&cached.block)
    }
}

fn update_cached_forest(
    cached: &mut CachedForest,
    map: &SightMap,
    felled: &[u32],
    planted: &[PlantedTreeView],
) {
    let trees = &map.trees;
    cached.down.resize(trees.len(), false);
    cached.down.fill(false);
    for &index in felled {
        if let Some(slot) = cached.down.get_mut(index as usize) {
            *slot = true;
        }
    }
    cached.old_down.resize(trees.len(), false);
    cached.old_down.fill(false);
    for &index in &cached.felled {
        if let Some(slot) = cached.old_down.get_mut(index as usize) {
            *slot = true;
        }
    }
    cached.changed_rooted.clear();
    for (idx, (&was, &now)) in cached.old_down.iter().zip(&cached.down).enumerate() {
        if was != now {
            cached.changed_rooted.push(trees[idx]);
        }
    }
    cached.changed_planted.clear();
    for &p in &cached.planted {
        if !planted.iter().any(|tree| tree.pos == p) {
            cached.changed_planted.push(p);
        }
    }
    for tree in planted {
        if !cached.planted.contains(&tree.pos) {
            cached.changed_planted.push(tree.pos);
        }
    }
    if cached.changed_rooted.len() + cached.changed_planted.len() <= 32 {
        let reach = i64::from(crate::TREE_SIGHT_SHARE_REACH) << Fixed::FRAC_BITS;
        let changed_rooted = &cached.changed_rooted;
        let changed_planted = &cached.changed_planted;
        let nearby = |pos: Vec2| {
            changed_rooted
                .iter()
                .chain(changed_planted)
                .any(|&changed| {
                    (i64::from(pos.x.raw) - i64::from(changed.x.raw)).abs() <= reach
                        && (i64::from(pos.y.raw) - i64::from(changed.y.raw)).abs() <= reach
                })
        };
        let nearby_standing = trees
            .iter()
            .zip(&cached.down)
            .filter(|&(&at, &is_down)| !is_down && nearby(at))
            .map(|(&at, _)| at);
        let nearby_planted = planted.iter().map(|tree| tree.pos).filter(|&at| nearby(at));
        cached.block.relay_trees(
            &cached.terrain,
            &|at| map.tier(at),
            (changed_rooted, changed_planted),
            nearby_standing,
            nearby_planted,
        );
    } else {
        let standing = trees
            .iter()
            .zip(&cached.down)
            .filter(|(_, is_down)| !**is_down)
            .map(|(at, _)| *at);
        cached.block = cached.terrain.with_trees(
            &|at| map.tier(at),
            standing,
            planted.iter().map(|tree| tree.pos),
        );
    }
    cached.felled.clear();
    cached.felled.extend_from_slice(felled);
    cached.planted.clear();
    cached.planted.extend(planted.iter().map(|tree| tree.pos));
}

#[derive(Clone, Copy, Debug)]
struct TrueSightViewer {
    from: Vec2,
    radius: Fixed,
}

/// Prepared tick-stamped visibility state for both playable teams (`Radiant` and `Dire`).
///
/// Compute or refresh in place via [`Sight::compute_into`] to reuse viewer buffers with zero
/// steady-state heap allocations.
#[derive(Clone, Debug)]
pub struct Sight {
    tick: Tick,
    map: MapId,
    all_vision: bool,
    pits: &'static [PitZone],
    terrain_cells: u32,
    cells: Arc<[u8]>,
    trees: Arc<[Vec2]>,
    schedule: rules::MatchSchedule,
    block: SightBlock,
    viewers: [SightViewers; 2],
    true_viewers: [Vec<TrueSightViewer>; 2],
}

impl Default for Sight {
    fn default() -> Self {
        let map = dota_sight_map();
        Self {
            tick: Tick::ZERO,
            map: map.map,
            all_vision: false,
            pits: map.pits,
            terrain_cells: map.terrain_cells,
            cells: Arc::clone(&map.cells),
            trees: Arc::clone(&map.trees),
            schedule: map.schedule,
            block: map.terrain.clone(),
            viewers: [SightViewers::default(), SightViewers::default()],
            true_viewers: [Vec::new(), Vec::new()],
        }
    }
}

impl Sight {
    /// Compute per-team ground sight and true sight for `tick` into `out`, reusing `out`'s
    /// internal viewer vectors and `cache`'s incrementally updated [`SightBlock`].
    pub fn compute_into(
        map: &SightMap,
        tick: Tick,
        frame: &VisionFrame<'_>,
        cache: &mut SightCache,
        out: &mut Sight,
    ) -> Result<(), SightError> {
        let block = cache.refresh_block(map, frame.felled_trees, frame.planted_trees)?;
        out.tick = tick;
        out.map = map.map;
        out.all_vision = frame.all_vision;
        out.pits = map.pits;
        out.terrain_cells = map.terrain_cells;
        if !Arc::ptr_eq(&out.cells, &map.cells) {
            out.cells = Arc::clone(&map.cells);
        }
        if !Arc::ptr_eq(&out.trees, &map.trees) {
            out.trees = Arc::clone(&map.trees);
        }
        out.schedule = map.schedule;
        if !out.block.same_layout(block) {
            out.block = block.clone();
        }
        let map_def = crate::map_of(map.map);
        let max_vis = Fixed::from_int(crate::MAX_VISION);
        for (idx, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            let side_viewers = &mut out.viewers[idx];
            side_viewers.viewers.clear();
            side_viewers.max_radius = 0;
            for viewer in unit_viewers(
                frame.units.iter(),
                team,
                frame.all_vision,
                map_def,
                &map.rules,
            ) {
                side_viewers.max_radius = side_viewers.max_radius.max(viewer.radius.raw);
                side_viewers.viewers.push(viewer);
            }
            for sight in frame.extra_sights {
                if sight.radius > 0 && serves_team(sight.team, team, frame.all_vision) {
                    let radius = Fixed::from_int(sight.radius).min(max_vis);
                    side_viewers.max_radius = side_viewers.max_radius.max(radius.raw);
                    side_viewers.viewers.push(Viewer {
                        from: sight.at,
                        radius,
                        flying: sight.flying,
                        cone: None,
                    });
                }
            }
            side_viewers
                .viewers
                .sort_unstable_by_key(|viewer| viewer.from.x.raw);

            let side_true = &mut out.true_viewers[idx];
            side_true.clear();
            for unit in frame
                .units
                .iter()
                .take(dotaoss_proto::limits::MAX_VIEW_UNITS)
            {
                if unit.team == team
                    && let Some(radius) = unit.true_sight_radius()
                    && radius > Fixed::ZERO
                {
                    side_true.push(TrueSightViewer {
                        from: unit.pos,
                        radius: radius.min(max_vis),
                    });
                }
            }
        }
        Ok(())
    }

    /// Append extra non-unit sight circles to an already-computed tick [`Sight`] (e.g. a ground
    /// bottle dropped by an event on the same tick).
    pub(crate) fn add_extra_sights(&mut self, extra_sights: &[ExtraSight]) {
        if extra_sights.is_empty() {
            return;
        }
        let max_vis = Fixed::from_int(crate::MAX_VISION);
        for (idx, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            let side_viewers = &mut self.viewers[idx];
            let before = side_viewers.viewers.len();
            for sight in extra_sights {
                if sight.radius > 0 && serves_team(sight.team, team, self.all_vision) {
                    let radius = Fixed::from_int(sight.radius).min(max_vis);
                    side_viewers.max_radius = side_viewers.max_radius.max(radius.raw);
                    side_viewers.viewers.push(Viewer {
                        from: sight.at,
                        radius,
                        flying: sight.flying,
                        cone: None,
                    });
                }
            }
            if side_viewers.viewers.len() != before {
                side_viewers
                    .viewers
                    .sort_unstable_by_key(|viewer| viewer.from.x.raw);
            }
        }
    }

    #[inline]
    pub const fn tick(&self) -> Tick {
        self.tick
    }

    #[inline]
    pub const fn block(&self) -> &SightBlock {
        &self.block
    }

    #[inline]
    pub fn trees(&self) -> &[Vec2] {
        &self.trees
    }

    #[inline]
    pub const fn schedule(&self) -> rules::MatchSchedule {
        self.schedule
    }

    /// Whether `team` has ground vision of `at`.
    #[inline]
    pub fn lit(&self, team: Team, at: Vec2) -> bool {
        self.lit_circle(team, at, 0)
    }

    /// Whether `team` sees the nearest point of a circle `(center, radius)`.
    pub fn lit_circle(&self, team: Team, center: Vec2, radius: i32) -> bool {
        match team {
            Team::Radiant => self.sees_with_viewers(&self.viewers[0], center, radius),
            Team::Dire => self.sees_with_viewers(&self.viewers[1], center, radius),
            Team::Neutral => {
                self.sees_with_viewers(&self.viewers[0], center, radius)
                    || self.sees_with_viewers(&self.viewers[1], center, radius)
            }
            Team::Demo => false,
        }
    }

    /// Whether `team` sees `(center, radius)` via this [`Sight`] or any additional non-unit
    /// [`ExtraSight`] circle (e.g. an Essence Distiller ground bottle tracked by a projector).
    pub(crate) fn lit_circle_with_extra(
        &self,
        team: Team,
        center: Vec2,
        radius: i32,
        extra: &[ExtraSight],
    ) -> bool {
        if self.lit_circle(team, center, radius) {
            return true;
        }
        if extra.is_empty() {
            return false;
        }
        let max_vis = Fixed::from_int(crate::MAX_VISION);
        extra.iter().any(|sight| {
            let serves = match team {
                Team::Radiant | Team::Dire => serves_team(sight.team, team, self.all_vision),
                Team::Neutral => {
                    serves_team(sight.team, Team::Radiant, self.all_vision)
                        || serves_team(sight.team, Team::Dire, self.all_vision)
                }
                Team::Demo => false,
            };
            if sight.radius <= 0 || !serves {
                return false;
            }
            let viewer = Viewer {
                from: sight.at,
                radius: Fixed::from_int(sight.radius).min(max_vis),
                flying: sight.flying,
                cone: None,
            };
            viewer.circle_probe(center, radius).is_some_and(|at| {
                self.clear_from(viewer.from, self.tier(viewer.from), viewer.flying, at)
            })
        })
    }

    /// Whether `team` has True Sight covering a body of radius `bound` standing at `at`.
    pub fn true_sight(&self, team: Team, at: Vec2, bound: Fixed) -> bool {
        let check = |viewers: &[TrueSightViewer]| {
            viewers
                .iter()
                .any(|viewer| viewer.from.within(at, viewer.radius + bound))
        };
        match team {
            Team::Radiant => check(&self.true_viewers[0]),
            Team::Dire => check(&self.true_viewers[1]),
            Team::Neutral => check(&self.true_viewers[0]) || check(&self.true_viewers[1]),
            Team::Demo => false,
        }
    }

    /// Whether `team` sees an opposing/neutral body standing at `at` with collision bound
    /// `bound` and `statuses`.
    pub fn sees(&self, team: Team, at: Vec2, bound: Fixed, statuses: StatusFlags) -> bool {
        if statuses.bits & (StatusFlags::HIDDEN_BODY | StatusFlags::TRUESIGHT_IMMUNE) != 0 {
            return false;
        }
        if !self.lit(team, at) {
            return false;
        }
        if statuses.bits & StatusFlags::INVISIBLE != 0 {
            return self.true_sight(team, at, bound);
        }
        true
    }

    /// Marks in `lit`, one bit per cell row-major from the south-west, every cell `team` sees.
    pub fn lit_bits(&self, team: Team, lit: &mut [u64]) {
        if lit.len() != LIT_WORDS {
            return;
        }
        lit.fill(0);
        let Some(idx) = crate::side_index(team) else {
            return;
        };
        let last = rules::GRID_CELLS - 1;
        for &viewer in &self.viewers[idx].viewers {
            let Some((cx, cy)) = CellGrid::cell_of(viewer.from) else {
                continue;
            };
            let reach = (viewer.radius.to_int() / rules::GRID_CELL_SIZE + 1) as usize;
            let tier = self.tier(viewer.from);
            for y in cy.saturating_sub(reach)..=(cy + reach).min(last) {
                let row = y * rules::GRID_CELLS;
                for x in cx.saturating_sub(reach)..=(cx + reach).min(last) {
                    let index = row + x;
                    let word = &mut lit[index >> 6];
                    let mask = 1u64 << (index & 63);
                    if *word & mask == 0
                        && self.sees_from(viewer, tier, CellGrid::cell_center((x, y)))
                    {
                        *word |= mask;
                    }
                }
            }
        }
    }

    /// Marks in `lit`, one bool per cell row-major from the south-west, every cell `team` sees.
    pub fn lit_cells(&self, team: Team, lit: &mut [bool]) {
        if lit.len() != rules::GRID_CELLS * rules::GRID_CELLS {
            return;
        }
        lit.fill(false);
        let Some(idx) = crate::side_index(team) else {
            return;
        };
        let last = rules::GRID_CELLS - 1;
        for &viewer in &self.viewers[idx].viewers {
            let Some((cx, cy)) = CellGrid::cell_of(viewer.from) else {
                continue;
            };
            let reach = (viewer.radius.to_int() / rules::GRID_CELL_SIZE + 1) as usize;
            let tier = self.tier(viewer.from);
            for y in cy.saturating_sub(reach)..=(cy + reach).min(last) {
                for x in cx.saturating_sub(reach)..=(cx + reach).min(last) {
                    let slot = &mut lit[y * rules::GRID_CELLS + x];
                    if !*slot {
                        *slot = self.sees_from(viewer, tier, CellGrid::cell_center((x, y)));
                    }
                }
            }
        }
    }

    #[inline]
    fn tier(&self, at: Vec2) -> u8 {
        tier_at(&self.cells, self.terrain_cells as usize, at)
    }

    fn sees_with_viewers(&self, eyes: &SightViewers, center: Vec2, radius: i32) -> bool {
        let reach = i64::from(eyes.max_radius) + (i64::from(radius.max(0)) << Fixed::FRAC_BITS);
        let x = i64::from(center.x.raw);
        let first = eyes
            .viewers
            .partition_point(|viewer| i64::from(viewer.from.x.raw) < x - reach);
        eyes.viewers[first..]
            .iter()
            .take_while(|viewer| i64::from(viewer.from.x.raw) <= x + reach)
            .any(|viewer| {
                viewer.circle_probe(center, radius).is_some_and(|at| {
                    self.clear_from(viewer.from, self.tier(viewer.from), viewer.flying, at)
                })
            })
    }

    #[inline]
    fn sees_from(&self, viewer: Viewer, tier: u8, at: Vec2) -> bool {
        viewer.circle_probe(at, 0).is_some()
            && self.clear_from(viewer.from, tier, viewer.flying, at)
    }

    #[inline]
    fn clear_from(&self, from: Vec2, tier: u8, flying: bool, at: Vec2) -> bool {
        self.block
            .spot_clear(from, tier, flying, at, self.tier(at), self.pits)
    }
}

/// The ground and the forest sight is worked over, as of one snapshot.
///
/// Sight lines of the stream's own side only: the flight of a scroll's
/// landing and the circle a strike shows are not on the wire.
#[derive(Clone, Debug)]
pub struct SightGround<G = MatchGeometry> {
    statics: Arc<G>,
    terrain: SightBlock,
    block: SightBlock,
    /// The map trees felled when the forest was laid, by index.
    felled: Vec<u32>,
    /// The trees put up by items when the forest was laid.
    planted: Vec<Vec2>,
}

impl<G: AsRef<MatchGeometry>> SightGround<G> {
    /// Refresh a received-forest cache during view preparation, not inside script callbacks.
    /// Reuses the static terrain+walls [`SightBlock`] and incrementally relays tree cells when
    /// only a small set of trees changed; no unit or hidden world state.
    pub fn refresh_forest(
        cache: &mut Option<Self>,
        statics: &Arc<G>,
        felled: &[u32],
        planted: &[PlantedTreeView],
    ) {
        if let Some(ground) = cache.as_mut()
            && Arc::ptr_eq(&ground.statics, statics)
        {
            if ground.fits_forest(felled, planted) {
                return;
            }
            if felled.len() > dotaoss_proto::limits::MAX_STATIC_TREES
                || planted.len() > dotaoss_proto::limits::MAX_PLANTED_TREES
            {
                *cache = None;
                return;
            }
            ground.update_forest(felled, planted);
            return;
        }
        *cache = Self::lay_forest(statics, felled, planted);
    }

    fn update_forest(&mut self, felled: &[u32], planted: &[PlantedTreeView]) {
        let geometry = self.statics.as_ref().as_ref();
        let trees = geometry.trees();
        let mut down = vec![false; trees.len()];
        for &index in felled {
            if let Some(slot) = down.get_mut(index as usize) {
                *slot = true;
            }
        }
        let mut old_down = vec![false; trees.len()];
        for &index in &self.felled {
            if let Some(slot) = old_down.get_mut(index as usize) {
                *slot = true;
            }
        }
        let mut changed_rooted = Vec::new();
        for (idx, (&was, &now)) in old_down.iter().zip(&down).enumerate() {
            if was != now {
                changed_rooted.push(trees[idx]);
            }
        }
        let mut changed_planted = Vec::new();
        for &p in &self.planted {
            if !planted.iter().any(|tree| tree.pos == p) {
                changed_planted.push(p);
            }
        }
        for tree in planted {
            if !self.planted.contains(&tree.pos) {
                changed_planted.push(tree.pos);
            }
        }
        if changed_rooted.len() + changed_planted.len() <= 32 {
            let reach = i64::from(crate::TREE_SIGHT_SHARE_REACH) << Fixed::FRAC_BITS;
            let nearby = |pos: Vec2| {
                changed_rooted
                    .iter()
                    .chain(&changed_planted)
                    .any(|&changed| {
                        (i64::from(pos.x.raw) - i64::from(changed.x.raw)).abs() <= reach
                            && (i64::from(pos.y.raw) - i64::from(changed.y.raw)).abs() <= reach
                    })
            };
            let nearby_standing = trees
                .iter()
                .zip(&down)
                .filter(|&(&at, &is_down)| !is_down && nearby(at))
                .map(|(&at, _)| at);
            let nearby_planted = planted.iter().map(|tree| tree.pos).filter(|&at| nearby(at));
            self.block.relay_trees(
                &self.terrain,
                &|at| geometry.ground_tier(at),
                (&changed_rooted, &changed_planted),
                nearby_standing,
                nearby_planted,
            );
        } else {
            let standing = trees
                .iter()
                .zip(&down)
                .filter(|(_, down)| !**down)
                .map(|(at, _)| *at);
            self.block = self.terrain.with_trees(
                &|at| geometry.ground_tier(at),
                standing,
                planted.iter().map(|tree| tree.pos),
            );
        }
        self.felled.clear();
        self.felled.extend_from_slice(felled);
        self.planted.clear();
        self.planted.extend(planted.iter().map(|tree| tree.pos));
    }

    /// The ground with the forest as `view` tells it; the map's own forest
    /// untouched without a view. Absent for a match on a grid of another
    /// size than the sight rule's.
    pub fn lay(statics: &Arc<G>, view: Option<&WorldView>) -> Option<Self> {
        if statics.as_ref().as_ref().terrain_cells() as usize != rules::GRID_CELLS {
            return None;
        }
        let (felled, planted) = view.map_or((&[][..], &[][..]), |view| {
            (&view.felled_trees[..], &view.planted_trees[..])
        });
        Self::lay_forest(statics, felled, planted)
    }

    /// O(GRID_CELLS² + static trees + planted trees); build once per received forest.
    /// Only the receiving seat's forest changes belong in these slices.
    pub fn lay_forest(
        statics: &Arc<G>,
        felled: &[u32],
        planted: &[PlantedTreeView],
    ) -> Option<Self> {
        let geometry = statics.as_ref().as_ref();
        if geometry.terrain_cells() as usize != rules::GRID_CELLS
            || felled.len() > dotaoss_proto::limits::MAX_STATIC_TREES
            || planted.len() > dotaoss_proto::limits::MAX_PLANTED_TREES
        {
            return None;
        }
        let mut walls = CellGrid::open();
        for &(x, y) in geometry.opaque_cells() {
            walls.close_cell(usize::from(x), usize::from(y));
        }
        let mut down = vec![false; geometry.trees().len()];
        for &index in felled {
            if let Some(down) = down.get_mut(index as usize) {
                *down = true;
            }
        }
        let standing = geometry
            .trees()
            .iter()
            .zip(&down)
            .filter(|(_, down)| !**down)
            .map(|(at, _)| *at);
        let terrain = SightBlock::of_terrain(&|at| geometry.ground_tier(at), &walls);
        let block = terrain.with_trees(
            &|at| geometry.ground_tier(at),
            standing,
            planted.iter().map(|tree| tree.pos),
        );
        Some(Self {
            statics: Arc::clone(statics),
            terrain,
            block,
            felled: felled.to_vec(),
            planted: planted.iter().map(|tree| tree.pos).collect(),
        })
    }

    /// Whether the forest laid is the one `view` tells.
    pub fn fits(&self, view: &WorldView) -> bool {
        self.fits_forest(&view.felled_trees, &view.planted_trees)
    }

    pub fn fits_forest(&self, felled: &[u32], planted: &[PlantedTreeView]) -> bool {
        self.felled == felled
            && self.planted.len() == planted.len()
            && self
                .planted
                .iter()
                .zip(planted)
                .all(|(&pos, tree)| pos == tree.pos)
    }

    /// Number of 64-bit words needed to store one visibility bit per map cell.
    pub const LIT_WORDS: usize = LIT_WORDS;

    /// Marks in `lit`, one bit per cell row-major from the south-west, every cell `team` sees
    /// through the given visible units and map vision grants. Leaves `lit` unchanged if its length
    /// is not [`Self::LIT_WORDS`].
    pub fn lit_units<'a>(
        &self,
        units: impl Iterator<Item = &'a UnitView> + 'a,
        team: Team,
        lit: &mut [u64],
    ) {
        self.lit_by(&self.viewers_among(units, team), lit);
    }

    /// The same for viewers gathered before.
    pub fn lit_by(&self, eyes: &SightViewers, lit: &mut [u64]) {
        if lit.len() != Self::LIT_WORDS {
            return;
        }
        lit.fill(0);
        let geometry = self.geometry();
        let last = rules::GRID_CELLS - 1;
        for &viewer in &eyes.viewers {
            let Some((cx, cy)) = CellGrid::cell_of(viewer.from) else {
                continue;
            };
            let reach = (viewer.radius.to_int() / rules::GRID_CELL_SIZE + 1) as usize;
            let tier = geometry.ground_tier(viewer.from);
            for y in cy.saturating_sub(reach)..=(cy + reach).min(last) {
                let row = y * rules::GRID_CELLS;
                for x in cx.saturating_sub(reach)..=(cx + reach).min(last) {
                    let index = row + x;
                    let word = &mut lit[index >> 6];
                    let mask = 1u64 << (index & 63);
                    if *word & mask == 0
                        && self.sees_from(viewer, tier, CellGrid::cell_center((x, y)))
                    {
                        *word |= mask;
                    }
                }
            }
        }
    }

    /// Reads one point from a visibility bitgrid filled by [`Self::lit_units`].
    #[must_use]
    pub fn bit_at(lit: &[u64], at: Vec2) -> bool {
        if lit.len() != Self::LIT_WORDS {
            return false;
        }
        let Some((cx, cy)) = CellGrid::cell_of(at) else {
            return false;
        };
        let index = cy * rules::GRID_CELLS + cx;
        lit[index >> 6] & (1u64 << (index & 63)) != 0
    }

    /// Marks in `lit`, one entry per cell row-major from the south-west,
    /// every cell `team` sees through units and grants in `view`. Leaves `lit` as it is
    /// when it is not one entry per cell.
    pub fn lit(&self, view: &WorldView, team: Team, lit: &mut [bool]) {
        if lit.len() != rules::GRID_CELLS * rules::GRID_CELLS {
            return;
        }
        lit.fill(false);
        let geometry = self.geometry();
        let all_vision = view.cheats.is_some_and(|c| c.all_vision);
        for viewer in viewers(
            view,
            team,
            all_vision,
            crate::map_of(geometry.map()),
            geometry.rules(),
        ) {
            let Some((cx, cy)) = CellGrid::cell_of(viewer.from) else {
                continue;
            };
            let reach = (viewer.radius.to_int() / rules::GRID_CELL_SIZE + 1) as usize;
            let tier = geometry.ground_tier(viewer.from);
            let last = rules::GRID_CELLS - 1;
            for y in cy.saturating_sub(reach)..=(cy + reach).min(last) {
                for x in cx.saturating_sub(reach)..=(cx + reach).min(last) {
                    let slot = &mut lit[y * rules::GRID_CELLS + x];
                    if !*slot {
                        *slot = self.sees_from(viewer, tier, CellGrid::cell_center((x, y)));
                    }
                }
            }
        }
    }

    /// Whether `team` sees a point through units and grants in `view`.
    pub fn sees(&self, view: &WorldView, team: Team, at: Vec2) -> bool {
        self.sees_circle(view, team, at, 0)
    }

    /// Whether the sight of a viewer reaches the nearest part of a circular effect.
    pub(crate) fn sees_circle(
        &self,
        view: &WorldView,
        team: Team,
        center: Vec2,
        radius: i32,
    ) -> bool {
        let all_vision = view.cheats.is_some_and(|c| c.all_vision);
        self.sees_units_with_all_vision(view.units.iter(), team, all_vision, center, radius)
    }

    pub(crate) fn prepare_viewers_with_extra(
        &self,
        view: &WorldView,
        team: Team,
        extra: &[ExtraSight],
    ) -> SightViewers {
        let mut base = self.prepare_unit_viewers(view, team);
        if !extra.is_empty() {
            let all_vision = view.cheats.is_some_and(|c| c.all_vision);
            Self::extend_viewers_with_extra(&mut base, team, all_vision, extra);
        }
        base
    }

    pub(crate) fn prepare_unit_viewers(&self, view: &WorldView, team: Team) -> SightViewers {
        let all_vision = view.cheats.is_some_and(|c| c.all_vision);
        self.gather_viewers(view.units.iter(), team, all_vision)
    }

    /// What `team` sees through these visible units and map vision grants, gathered once for many questions
    /// about points: units that see nothing for the team are not looked at again.
    pub fn viewers_among<'a>(
        &self,
        units: impl Iterator<Item = &'a UnitView> + 'a,
        team: Team,
    ) -> SightViewers {
        self.gather_viewers(units, team, false)
    }

    fn gather_viewers<'a>(
        &self,
        units: impl Iterator<Item = &'a UnitView> + 'a,
        team: Team,
        all_vision: bool,
    ) -> SightViewers {
        let geometry = self.geometry();
        let map = crate::map_of(geometry.map());
        let mut viewers: Vec<_> =
            unit_viewers(units, team, all_vision, map, geometry.rules()).collect();
        let max_radius = viewers
            .iter()
            .map(|viewer| viewer.radius.raw)
            .max()
            .unwrap_or(0);
        viewers.sort_unstable_by_key(|viewer| viewer.from.x.raw);
        SightViewers {
            viewers,
            max_radius,
        }
    }

    pub(crate) fn extend_viewers_with_extra(
        eyes: &mut SightViewers,
        team: Team,
        all_vision: bool,
        extra: &[ExtraSight],
    ) {
        let max_vis = Fixed::from_int(crate::MAX_VISION);
        let before = eyes.viewers.len();
        for sight in extra {
            if sight.radius > 0 && serves_team(sight.team, team, all_vision) {
                let radius = Fixed::from_int(sight.radius).min(max_vis);
                eyes.max_radius = eyes.max_radius.max(radius.raw);
                eyes.viewers.push(Viewer {
                    from: sight.at,
                    radius,
                    flying: sight.flying,
                    cone: None,
                });
            }
        }
        if eyes.viewers.len() != before {
            eyes.viewers
                .sort_unstable_by_key(|viewer| viewer.from.x.raw);
        }
    }

    /// Whether one of `eyes` sees a point.
    pub fn seen_by(&self, eyes: &SightViewers, at: Vec2) -> bool {
        self.sees_with_viewers(eyes, at, 0)
    }

    pub(crate) fn sees_with_viewers(&self, eyes: &SightViewers, center: Vec2, radius: i32) -> bool {
        let reach = i64::from(eyes.max_radius) + (i64::from(radius.max(0)) << Fixed::FRAC_BITS);
        let x = i64::from(center.x.raw);
        let first = eyes
            .viewers
            .partition_point(|viewer| i64::from(viewer.from.x.raw) < x - reach);
        let geometry = self.geometry();
        eyes.viewers[first..]
            .iter()
            .take_while(|viewer| i64::from(viewer.from.x.raw) <= x + reach)
            .any(|viewer| {
                viewer.circle_probe(center, radius).is_some_and(|at| {
                    self.clear_from(
                        viewer.from,
                        geometry.ground_tier(viewer.from),
                        viewer.flying,
                        at,
                    )
                })
            })
    }

    /// O(visible units × maximum sight ray length), bounded by the view and grid limits.
    pub fn sees_units<'a>(
        &self,
        units: impl Iterator<Item = &'a UnitView> + 'a,
        team: Team,
        at: Vec2,
    ) -> bool {
        self.sees_units_with_all_vision(units, team, false, at, 0)
    }

    fn sees_units_with_all_vision<'a>(
        &self,
        units: impl Iterator<Item = &'a UnitView> + 'a,
        team: Team,
        all_vision: bool,
        center: Vec2,
        radius: i32,
    ) -> bool {
        let geometry = self.geometry();
        unit_viewers(
            units,
            team,
            all_vision,
            crate::map_of(geometry.map()),
            geometry.rules(),
        )
        .any(|viewer| {
            viewer.circle_probe(center, radius).is_some_and(|at| {
                self.clear_from(
                    viewer.from,
                    geometry.ground_tier(viewer.from),
                    viewer.flying,
                    at,
                )
            })
        })
    }

    /// The server's rule for one viewer and one point: inside its vision,
    /// on ground no higher than its own or in its near field (unless flying vision), along a line
    /// nothing stops.
    fn sees_from(&self, viewer: Viewer, tier: u8, at: Vec2) -> bool {
        viewer.circle_probe(at, 0).is_some()
            && self.clear_from(viewer.from, tier, viewer.flying, at)
    }

    fn clear_from(&self, from: Vec2, tier: u8, flying: bool, at: Vec2) -> bool {
        let geometry = self.geometry();
        let pits = crate::map_of(geometry.map()).boss_zones;
        self.block
            .spot_clear(from, tier, flying, at, geometry.ground_tier(at), pits)
    }

    /// The static match metadata backing this sight ground.
    pub(crate) fn geometry(&self) -> &MatchGeometry {
        self.statics.as_ref().as_ref()
    }
}

/// What a team sees through at one moment, from west to east.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SightViewers {
    viewers: Vec<Viewer>,
    max_radius: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Viewer {
    from: Vec2,
    radius: Fixed,
    flying: bool,
    cone: Option<SightCone>,
}

impl Viewer {
    fn circle_probe(self, center: Vec2, radius: i32) -> Option<Vec2> {
        crate::circle_sight_probe(self.from, self.radius, center, radius)
            .filter(|&at| SightCone::permits(self.cone, self.from, at))
    }
}

/// Whether the authorized view reports flying vision for this body.
fn unit_has_flying_vision(unit: &UnitView) -> bool {
    unit.statuses.bits & StatusFlags::FLYING_VISION != 0
}

fn viewers<'a>(
    view: &'a WorldView,
    team: Team,
    all_vision: bool,
    map: &'a MapDef,
    rules: &MatchRules,
) -> impl Iterator<Item = Viewer> + 'a {
    unit_viewers(view.units.iter(), team, all_vision, map, rules)
}

fn serves_team(side: Team, viewer: Team, all_vision: bool) -> bool {
    side == viewer
        || (all_vision && viewer != Team::Neutral && matches!(side, Team::Radiant | Team::Dire))
}

fn unit_viewers<'a>(
    units: impl Iterator<Item = &'a UnitView> + 'a,
    team: Team,
    all_vision: bool,
    map: &'a MapDef,
    rules: &MatchRules,
) -> impl Iterator<Item = Viewer> + 'a {
    let blockers = crate::active_base_blockers(map, rules);
    let max_vis = Fixed::from_int(crate::MAX_VISION);
    units
        .take(dotaoss_proto::limits::MAX_VIEW_UNITS)
        .flat_map(move |unit| {
            let pit_blind = crate::unit_definition_of_view(map, unit)
                .is_some_and(|def| def.pit_blind)
                || unit.kind == UnitKind::Courier;
            let own = if serves_team(unit.team, team, all_vision) {
                let rad = crate::pit_vision(
                    unit.vision_radius().unwrap_or(Fixed::ZERO),
                    pit_blind,
                    unit.pos,
                    map.boss_zones,
                )
                .min(max_vis);
                (rad > Fixed::ZERO).then(|| Viewer {
                    from: unit.pos,
                    radius: rad,
                    flying: unit_has_flying_vision(unit),
                    cone: SightCone::from_unit(unit),
                })
            } else {
                None
            };
            let grant = unit
                .vision_grant
                .filter(|(side, _)| serves_team(*side, team, all_vision))
                .map(|(_, rad)| rad.min(max_vis))
                .filter(|&rad| rad > Fixed::ZERO)
                .map(|radius| Viewer {
                    from: unit.pos,
                    radius,
                    flying: false,
                    cone: None,
                });
            own.into_iter().chain(grant)
        })
        .chain(
            blockers
                .iter()
                .filter(move |blocker| serves_team(blocker.team, team, all_vision))
                .map(|blocker| Viewer {
                    from: blocker.at,
                    radius: Fixed::from_int(crate::BASE_BLOCKER_VISION),
                    flying: false,
                    cone: None,
                }),
        )
}

/// Walk the map's sight cells in order along a tether line (`source` to `head`). Only consecutive
/// intervals of sight may be joined, and an endpoint inside a cell shrouded by invisibility is
/// never used to terminate a span.
pub fn visible_tether_spans(
    source: Vec2,
    head: Vec2,
    sees_source: bool,
    sees_head: bool,
    sees_point: impl Fn(Vec2) -> bool,
) -> Vec<TetherSpan> {
    let raw = |point: Vec2| [i64::from(point.x.raw), i64::from(point.y.raw)];
    let (start, end) = (raw(source), raw(head));
    let boundaries = tether_grid_crossings(start, end);
    let point = |(numerator, denominator)| interpolate_tether(start, end, numerator, denominator);
    let mut spans: Vec<TetherSpan> = Vec::new();
    let last = boundaries.len() - 2;
    for (index, pair) in boundaries.windows(2).enumerate() {
        let (begin, end) = (point(pair[0]), point(pair[1]));
        let begin_visible = sees_point(begin);
        let end_visible = sees_point(end);
        // Ground may be lit while an entity is hidden. Its cell must not
        // expose the exact coordinate at which the chain would end.
        if (index == 0 && !sees_source && begin_visible)
            || (index == last && !sees_head && end_visible)
        {
            continue;
        }
        let sample = |weight| {
            let at = interpolate_tether(raw(begin), raw(end), weight, 1024);
            (at, sees_point(at))
        };
        let samples = [
            (begin, begin_visible),
            sample(1),
            sample(512),
            sample(1023),
            (end, end_visible),
        ];
        for (left, right) in samples.into_iter().zip(samples.into_iter().skip(1)) {
            let (begin, end) = match (left.1, right.1) {
                (true, true) => (left.0, right.0),
                (true, false) => (left.0, visible_tether_edge(left.0, right.0, &sees_point)),
                (false, true) => (visible_tether_edge(right.0, left.0, &sees_point), right.0),
                (false, false) => continue,
            };
            let reaches_head = index == last && sees_head && end == head;
            if let Some(previous) = spans.last_mut()
                && previous.end == begin
            {
                previous.end = end;
                previous.reaches_head = reaches_head;
            } else {
                if spans.len() == dotaoss_proto::game_limits::MAX_TETHER_SPANS {
                    return spans;
                }
                spans.push(TetherSpan {
                    start: begin,
                    end,
                    reaches_source: index == 0 && sees_source && begin == source,
                    reaches_head,
                });
            }
        }
    }
    spans
}

fn tether_grid_crossings(start: [i64; 2], end: [i64; 2]) -> Vec<(i64, i64)> {
    const CELL: i64 = (rules::GRID_CELL_SIZE as i64) << Fixed::FRAC_BITS;
    let crosses = |axis: usize| {
        let delta = end[axis] - start[axis];
        let (low, high) = (start[axis].min(end[axis]), start[axis].max(end[axis]));
        (low.div_euclid(CELL) + 1..=(high - 1).div_euclid(CELL))
            .map(move |cell| ((cell * CELL - start[axis]).abs(), delta.abs()))
    };
    let cmp = |a: &(i64, i64), b: &(i64, i64)| {
        (i128::from(a.0) * i128::from(b.1)).cmp(&(i128::from(b.0) * i128::from(a.1)))
    };
    let mut boundaries = Vec::from([(0, 1), (1, 1)]);
    boundaries.extend(crosses(0));
    boundaries.extend(crosses(1));
    boundaries.sort_unstable_by(cmp);
    boundaries.dedup_by(|a, b| cmp(a, b).is_eq());
    boundaries
}

fn visible_tether_edge(
    mut visible: Vec2,
    mut hidden: Vec2,
    sees_point: &impl Fn(Vec2) -> bool,
) -> Vec2 {
    let midpoint = |a: Fixed, b: Fixed| Fixed {
        raw: ((i64::from(a.raw) + i64::from(b.raw)) / 2) as i32,
    };
    for _ in 0..i32::BITS {
        let middle = Vec2 {
            x: midpoint(visible.x, hidden.x),
            y: midpoint(visible.y, hidden.y),
        };
        if middle == visible || middle == hidden {
            break;
        }
        if sees_point(middle) {
            visible = middle;
        } else {
            hidden = middle;
        }
    }
    visible
}

fn interpolate_tether(start: [i64; 2], end: [i64; 2], numerator: i64, denominator: i64) -> Vec2 {
    let axis = |axis: usize| {
        let delta = i128::from(end[axis] - start[axis]);
        let offset = delta * i128::from(numerator) / i128::from(denominator);
        Fixed {
            raw: (i128::from(start[axis]) + offset) as i32,
        }
    };
    Vec2 {
        x: axis(0),
        y: axis(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{
        Angle, Attributes, CheatSwitches, EntityId, HeroId, MapId, MatchInfo, ObjectiveSet, Pick,
        RulePreset, RuneSet, SlotId, StatusFlags, TickMode, UnitKind, UnitView,
    };

    fn cliff_statics() -> Arc<MatchGeometry> {
        let mut cells = vec![0x80u8; rules::GRID_CELLS * rules::GRID_CELLS];
        for y in 0..rules::GRID_CELLS {
            for x in (rules::GRID_CELLS / 2)..rules::GRID_CELLS {
                cells[y * rules::GRID_CELLS + x] = 0x82;
            }
        }
        let mut rle = Vec::new();
        let mut i = 0;
        while i < cells.len() {
            let v = cells[i];
            let mut run = 1u16;
            while i + usize::from(run) < cells.len()
                && cells[i + usize::from(run)] == v
                && run < u16::MAX
            {
                run += 1;
            }
            rle.push((run, v));
            i += usize::from(run);
        }
        let info = MatchInfo {
            match_id: 1,
            map: MapId(0),
            map_edition: dotaoss_proto::MapEdition::From7023,
            tick_rate: 30,
            mode: TickMode::Lockstep,
            picks: vec![
                Pick {
                    slot: SlotId::of::<0>(),
                    team: Team::Radiant,
                    hero: HeroId::NIGHT_STALKER,
                },
                Pick {
                    slot: SlotId::of::<1>(),
                    team: Team::Dire,
                    hero: HeroId::PUDGE,
                },
            ],
            neutral_items: false,
            cheats: true,
            catalogue: crate::Catalogue::FULL.items(),
            rules: dotaoss_proto::MatchRules {
                pregame_ticks: dotaoss_proto::Ticks::ZERO,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..crate::rules_for(MapId(0), RulePreset::SoloMid)
            },
        };
        MatchGeometry::with_custom_terrain(
            &info,
            Vec::new(),
            rules::GRID_CELLS as u32,
            rle,
            Vec::new(),
        )
        .expect("valid match geometry")
    }

    fn unit_at(id: u32, team: Team, pos: Vec2, vision: i32) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            barriers: Vec::new(),
            id: EntityId::new(id, 1),
            kind: UnitKind::Hero,
            team,
            pos,
            facing: Angle::default(),
            hp: 600,
            max_hp: 600,
            mana: 300,
            max_mana: 300,
            move_speed: Fixed::from_int(300),
            attack_damage: 50,
            attack_damage_min: 50,
            attack_damage_max: 50,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            attack_range: Fixed::from_int(150),
            attack_time: dotaoss_proto::GameSpan::from_millis(1700),
            attack_point: dotaoss_proto::GameSpan::from_millis(300),
            attack_speed: Fixed::from_int(100),
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(HeroId::NIGHT_STALKER),
            owner: Some(SlotId::of::<0>()),
            level: 6,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            town_portal: None,
            neutral_creep: None,
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            gathering: None,
            lit_for: None,
            forced: None,
            creep_tier: None,
            action: None,
            is_illusion: false,
            neutral: None,
            host: None,
            look: 0,
            upgrades: dotaoss_proto::UnitUpgrades::default(),
            template: None,
            summoned_by: None,
            own: Some(dotaoss_proto::OwnUnitView {
                vision_radius: Fixed::from_int(vision),
                true_sight_radius: Fixed::ZERO,
                ..Default::default()
            }),
        }
    }

    #[test]
    fn flying_vision_sees_uphill_and_all_vision_unions_both_sides() {
        let statics = cliff_statics();
        let low = CellGrid::cell_center((rules::GRID_CELLS / 2 - 2, rules::GRID_CELLS / 2));
        let high = CellGrid::cell_center((rules::GRID_CELLS / 2 + 2, rules::GRID_CELLS / 2));
        let far_dire = CellGrid::cell_center((rules::GRID_CELLS - 32, rules::GRID_CELLS / 2));
        assert!(statics.ground_tier(low) < statics.ground_tier(high));

        let ground = SightGround::lay(&statics, None).expect("sight ground");
        let sight_map = SightMap::from_geometry(&statics).expect("sight map");
        let mut cache = SightCache::new();
        let mut sight = Sight::default();

        let mut rad = unit_at(1, Team::Radiant, low, 1000);
        let mut view = WorldView {
            tick: Tick::new(1),
            units: vec![rad.clone()],
            ..Default::default()
        };
        assert!(!ground.sees(&view, Team::Radiant, high));
        Sight::compute_into(
            &sight_map,
            Tick::new(1),
            &VisionFrame::from_view(&view),
            &mut cache,
            &mut sight,
        )
        .expect("compute");
        assert!(!sight.lit(Team::Radiant, high));

        rad.statuses.bits |= StatusFlags::FLYING_VISION;
        view.units[0] = rad;
        assert!(ground.sees(&view, Team::Radiant, high));
        Sight::compute_into(
            &sight_map,
            Tick::new(2),
            &VisionFrame::from_view(&view),
            &mut cache,
            &mut sight,
        )
        .expect("compute");
        assert!(sight.lit(Team::Radiant, high));

        let dire = unit_at(2, Team::Dire, far_dire, 800);
        view.units.push(dire);
        assert!(!ground.sees(&view, Team::Radiant, far_dire));
        view.cheats = Some(CheatSwitches {
            all_vision: true,
            creeps: true,
            free_spells: false,
            towers: true,
            regen: true,
            xp: true,
        });
        assert!(ground.sees(&view, Team::Radiant, far_dire));
        Sight::compute_into(
            &sight_map,
            Tick::new(3),
            &VisionFrame::from_view(&view),
            &mut cache,
            &mut sight,
        )
        .expect("compute");
        assert!(sight.lit(Team::Radiant, far_dire));
    }

    #[test]
    fn sight_compute_into_checks_true_sight_and_invisibility() {
        let map = SightMap::of(crate::DOTA_ID).expect("dota sight map");
        let spot = crate::map_of(crate::DOTA_ID).fountains[0];
        let nearby = Vec2::from_ints(spot.x.to_int() + 180, spot.y.to_int() + 180);
        let outside_true_sight = Vec2::from_ints(spot.x.to_int() + 450, spot.y.to_int() + 450);
        let mut rad = unit_at(1, Team::Radiant, spot, 1000);
        rad.set_true_sight_radius(Some(Fixed::from_int(300)));
        let view = WorldView {
            tick: Tick::new(5),
            units: vec![rad],
            ..Default::default()
        };
        let mut cache = SightCache::new();
        let mut sight = Sight::default();
        Sight::compute_into(
            map,
            Tick::new(5),
            &VisionFrame::from_view(&view),
            &mut cache,
            &mut sight,
        )
        .expect("compute");
        assert_eq!(sight.tick(), Tick::new(5));
        assert!(sight.lit(Team::Radiant, nearby));
        assert!(sight.true_sight(Team::Radiant, nearby, Fixed::from_int(24)));
        assert!(sight.sees(
            Team::Radiant,
            nearby,
            Fixed::from_int(24),
            StatusFlags {
                bits: StatusFlags::INVISIBLE
            }
        ));
        assert!(!sight.sees(
            Team::Radiant,
            outside_true_sight,
            Fixed::from_int(24),
            StatusFlags {
                bits: StatusFlags::INVISIBLE
            }
        ));
        assert!(!sight.sees(
            Team::Radiant,
            nearby,
            Fixed::from_int(24),
            StatusFlags {
                bits: StatusFlags::INVISIBLE | StatusFlags::TRUESIGHT_IMMUNE
            }
        ));
    }

    #[test]
    fn prepared_viewers_match_full_sight_queries_at_point_and_circle_boundaries() {
        let statics = cliff_statics();
        let ground = SightGround::lay(&statics, None).expect("sight ground");
        let mut view = WorldView {
            units: vec![
                unit_at(1, Team::Radiant, Vec2::from_ints(9000, 9000), 300),
                unit_at(2, Team::Dire, Vec2::from_ints(9500, 9000), 1000),
                unit_at(3, Team::Neutral, Vec2::from_ints(9750, 9050), 0),
            ],
            ..Default::default()
        };
        view.units[2].vision_grant = Some((Team::Radiant, Fixed::from_int(250)));
        for team in [Team::Radiant, Team::Dire, Team::Neutral] {
            let eyes = ground.prepare_viewers_with_extra(&view, team, &[]);
            for x in (8600..=10200).step_by(25) {
                for y in [8700, 9000, 9300] {
                    for radius in [-10, 0, 200, 400, i32::MAX] {
                        let point = Vec2::from_ints(x, y);
                        assert_eq!(
                            ground.sees_with_viewers(&eyes, point, radius),
                            ground.sees_circle(&view, team, point, radius),
                            "{team:?} {point:?} radius {radius}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn incremental_refresh_forest_matches_full_lay_forest_exactly() {
        let info = MatchInfo {
            match_id: 2,
            map: MapId(0),
            map_edition: dotaoss_proto::MapEdition::From7023,
            tick_rate: 30,
            mode: TickMode::Lockstep,
            picks: vec![
                Pick {
                    slot: SlotId::of::<0>(),
                    team: Team::Radiant,
                    hero: HeroId::NIGHT_STALKER,
                },
                Pick {
                    slot: SlotId::of::<1>(),
                    team: Team::Dire,
                    hero: HeroId::PUDGE,
                },
            ],
            neutral_items: false,
            cheats: false,
            catalogue: crate::Catalogue::FULL.items(),
            rules: crate::rules_for(MapId(0), RulePreset::SoloMid),
        };
        let total_cells = rules::GRID_CELLS * rules::GRID_CELLS;
        let mut rle = Vec::new();
        let mut remaining = total_cells;
        while remaining > 0 {
            let chunk = remaining.min(usize::from(u16::MAX));
            rle.push((chunk as u16, 0x80u8));
            remaining -= chunk;
        }
        let statics = MatchGeometry::with_custom_terrain(
            &info,
            vec![
                Vec2::from_ints(8000, 8000),
                Vec2::from_ints(8128, 8000),
                Vec2::from_ints(8256, 8000),
                Vec2::from_ints(9500, 9500),
            ],
            rules::GRID_CELLS as u32,
            rle,
            vec![(120, 120)],
        )
        .expect("geometry");
        let sight_map = SightMap::from_geometry(&statics).expect("sight map");
        let mut ground_cache = None;
        let mut sight_cache = SightCache::new();
        let tree = |id, x, y| PlantedTreeView {
            id,
            pos: Vec2::from_ints(x, y),
            kind: dotaoss_proto::TreeKind::Ordinary,
        };
        let steps: &[(&[u32], &[PlantedTreeView])] = &[
            (&[], &[]),
            (&[1], &[]),
            (&[0, 1], &[tree(0, 8128, 8064)]),
            (&[0], &[tree(0, 8128, 8064), tree(1, 9500, 9564)]),
            (&[2, 3], &[]),
            (&[], &[]),
        ];
        for &(felled, planted) in steps {
            SightGround::refresh_forest(&mut ground_cache, &statics, felled, planted);
            let incremental = ground_cache.as_ref().expect("cached");
            let full = SightGround::lay_forest(&statics, felled, planted).expect("full");
            assert_eq!(
                incremental.block, full.block,
                "felled={felled:?} planted={planted:?}"
            );
            let cached_block = sight_cache
                .refresh_block(&sight_map, felled, planted)
                .expect("refresh block");
            assert_eq!(
                *cached_block, full.block,
                "SightCache block mismatch for felled={felled:?} planted={planted:?}"
            );
        }
    }

    #[test]
    fn sight_line_slot_spreads_whole_unit_y_changes() {
        use std::collections::BTreeSet;
        let from_y_slots: BTreeSet<usize> = (0..256)
            .map(|dy| {
                SightLine {
                    from: Vec2::from_ints(8000, 8000 + dy),
                    to: Vec2::from_ints(8500, 8500),
                    tier: 1,
                }
                .slot()
            })
            .collect();
        let to_y_slots: BTreeSet<usize> = (0..256)
            .map(|dy| {
                SightLine {
                    from: Vec2::from_ints(8000, 8000),
                    to: Vec2::from_ints(8500, 8500 + dy),
                    tier: 1,
                }
                .slot()
            })
            .collect();
        assert!(
            from_y_slots.len() >= 240,
            "from.y slots collapsed: {}",
            from_y_slots.len()
        );
        assert!(
            to_y_slots.len() >= 240,
            "to.y slots collapsed: {}",
            to_y_slots.len()
        );
    }
}
