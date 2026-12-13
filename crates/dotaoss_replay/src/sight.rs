//! What a side sees, worked out as the server works it out.
//!
//! The server tells a client only what its side sees; this lays the same
//! rule over the ground to say which cells those are, to shade the rest.
//! The rule is [`dotaoss_core::SightBlock`]: the ground, the map's fog blocker
//! walls and the trees standing now, which a snapshot tells by the map's
//! felled trees and the planted ones.

use std::sync::Arc;

use dotaoss_core::{CellGrid, SightBlock, rules};
use dotaoss_proto::{
    EntityId, EventKind, Fixed, ItemId, StatusFlags, Team, UnitKind, UnitView, Vec2, WorldView,
};

use crate::match_info::MatchGeometry;

/// Non-unit ordinary sight circle (e.g. a dormant Essence Distiller bottle on the ground).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ExtraSight {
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
#[derive(Clone, Debug, Default)]
pub(crate) struct GroundDistillerTracker {
    bottles: Vec<GroundDistillerSight>,
}

impl GroundDistillerTracker {
    pub(crate) fn clear(&mut self) {
        self.bottles.clear();
    }

    pub(crate) fn observe_events(
        &mut self,
        events: &[EventKind],
        tick: u32,
        mut team_of: impl FnMut(EntityId) -> Option<Team>,
    ) {
        let Some(spec) =
            dotaoss_core::item_def(ItemId::ESSENCE_DISTILLER).and_then(|def| match def.effect {
                dotaoss_core::UseSpec::SoulRelease(spec)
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
                at: dotaoss_core::clamp_to_map(spot),
                ticks_left: spec.ground_duration_ticks,
                latched: false,
                latch_range: spec.latch_range,
                latch_vision: spec.latch_vision,
                linger_ticks: spec.linger_vision_ticks,
                last_tick: tick,
            });
        }
    }

    pub(crate) fn advance(&mut self, raw: &WorldView, is_illusion: impl Fn(&UnitView) -> bool) {
        self.bottles.retain_mut(|bottle| {
            let Some(delta) = raw.tick.checked_sub(bottle.last_tick) else {
                // Backward seek: conservatively discard non-unit sights.
                return false;
            };
            bottle.last_tick = raw.tick;
            if delta == 0 {
                return bottle.ticks_left > 0;
            }
            if delta > 1 && !bottle.latched {
                // Non-consecutive jump without intermediate unit positions: an unobserved enemy
                // hero could have latched and expired the bottle, so withhold conservatively.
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

    pub(crate) fn extra_sights(&self) -> Vec<ExtraSight> {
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
        planted: &[Vec2],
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

    fn update_forest(&mut self, felled: &[u32], planted: &[Vec2]) {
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
            if !planted.contains(&p) {
                changed_planted.push(p);
            }
        }
        for &p in planted {
            if !self.planted.contains(&p) {
                changed_planted.push(p);
            }
        }
        if changed_rooted.len() + changed_planted.len() <= 32 {
            let reach = i64::from(dotaoss_core::TREE_SIGHT_SHARE_REACH) << Fixed::FRAC_BITS;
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
            let nearby_planted = planted.iter().copied().filter(|&at| nearby(at));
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
                planted.iter().copied(),
            );
        }
        self.felled.clear();
        self.felled.extend_from_slice(felled);
        self.planted.clear();
        self.planted.extend_from_slice(planted);
    }

    /// The ground with the forest as `view` tells it; the map's own forest
    /// untouched without a view. Absent for a match on a grid of another
    /// size than the sight rule's.
    pub fn lay(statics: &Arc<G>, view: Option<&WorldView>) -> Option<Self> {
        if statics.as_ref().as_ref().terrain_cells() as usize != rules::GRID_CELLS {
            return None;
        }
        let (felled, planted) = view.map_or((Vec::new(), Vec::new()), |view| {
            (view.felled_trees.clone(), view.planted_trees.clone())
        });
        Self::lay_forest(statics, &felled, &planted)
    }

    /// O(GRID_CELLS² + static trees + planted trees); build once per received forest.
    /// Only the receiving seat's forest changes belong in these slices.
    pub fn lay_forest(statics: &Arc<G>, felled: &[u32], planted: &[Vec2]) -> Option<Self> {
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
            planted.iter().copied(),
        );
        Some(Self {
            statics: Arc::clone(statics),
            terrain,
            block,
            felled: felled.to_vec(),
            planted: planted.to_vec(),
        })
    }

    /// Whether the forest laid is the one `view` tells.
    pub fn fits(&self, view: &WorldView) -> bool {
        self.fits_forest(&view.felled_trees, &view.planted_trees)
    }
    pub fn fits_forest(&self, felled: &[u32], planted: &[Vec2]) -> bool {
        self.felled == felled && self.planted == planted
    }

    /// Number of 64-bit words needed to store one visibility bit per map cell.
    pub const LIT_WORDS: usize = rules::GRID_CELLS * rules::GRID_CELLS / 64;

    /// Marks in `lit`, one bit per cell row-major from the south-west, every cell `team` sees
    /// through the given visible units and map vision grants. Leaves `lit` unchanged if its length
    /// is not [`Self::LIT_WORDS`].
    pub fn lit_units<'a>(
        &self,
        units: impl Iterator<Item = &'a dotaoss_proto::UnitView> + 'a,
        team: Team,
        lit: &mut [u64],
    ) {
        self.lit_units_with_all_vision(units, team, false, lit);
    }

    fn lit_units_with_all_vision<'a>(
        &self,
        units: impl Iterator<Item = &'a dotaoss_proto::UnitView> + 'a,
        team: Team,
        all_vision: bool,
        lit: &mut [u64],
    ) {
        if lit.len() != Self::LIT_WORDS {
            return;
        }
        lit.fill(0);
        let geometry = self.geometry();
        let last = rules::GRID_CELLS - 1;
        for viewer in unit_viewers(
            units,
            team,
            all_vision,
            dotaoss_core::map_of(geometry.map()),
            geometry.rules(),
        ) {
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
            dotaoss_core::map_of(geometry.map()),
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
        let geometry = self.geometry();
        let all_vision = view.cheats.is_some_and(|c| c.all_vision);
        let mut viewers: Vec<_> = viewers(
            view,
            team,
            all_vision,
            dotaoss_core::map_of(geometry.map()),
            geometry.rules(),
        )
        .collect();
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
        let max_vis = Fixed::from_int(dotaoss_core::MAX_VISION);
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

    pub(crate) fn sees_with_viewers(&self, eyes: &SightViewers, center: Vec2, radius: i32) -> bool {
        // An eye outside this horizontal interval cannot reach even the closest rim.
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
        units: impl Iterator<Item = &'a dotaoss_proto::UnitView> + 'a,
        team: Team,
        at: Vec2,
    ) -> bool {
        self.sees_units_with_all_vision(units, team, false, at, 0)
    }

    fn sees_units_with_all_vision<'a>(
        &self,
        units: impl Iterator<Item = &'a dotaoss_proto::UnitView> + 'a,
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
            dotaoss_core::map_of(geometry.map()),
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
    /// on ground no higher than its own (unless flying vision), along a line nothing stops.
    fn sees_from(&self, viewer: Viewer, tier: u8, at: Vec2) -> bool {
        viewer.circle_probe(at, 0).is_some()
            && self.clear_from(viewer.from, tier, viewer.flying, at)
    }

    fn clear_from(&self, from: Vec2, tier: u8, flying: bool, at: Vec2) -> bool {
        let geometry = self.geometry();
        dotaoss_core::pit_sight_clear(dotaoss_core::map_of(geometry.map()).boss_zones, from, at)
            && (flying || (geometry.ground_tier(at) <= tier && self.block.clear(from, tier, at)))
    }

    /// The static match metadata backing this sight ground.
    pub(crate) fn geometry(&self) -> &MatchGeometry {
        self.statics.as_ref().as_ref()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SightViewers {
    viewers: Vec<Viewer>,
    max_radius: i32,
}

#[derive(Clone, Copy, Debug)]
struct Viewer {
    from: Vec2,
    radius: Fixed,
    flying: bool,
    cone: Option<dotaoss_core::SightCone>,
}

impl Viewer {
    fn circle_probe(self, center: Vec2, radius: i32) -> Option<Vec2> {
        dotaoss_core::circle_sight_probe(self.from, self.radius, center, radius)
            .filter(|&at| dotaoss_core::SightCone::permits(self.cone, self.from, at))
    }
}

/// Whether the authorized view reports flying vision for this body.
fn unit_has_flying_vision(unit: &dotaoss_proto::UnitView) -> bool {
    unit.statuses.bits & dotaoss_proto::StatusFlags::FLYING_VISION != 0
}

/// A grant contributes ground sight only to the team it names. No unit of the game sees farther than
/// [`dotaoss_core::MAX_VISION`], so neither does one here, whatever a view says: a view of thousands
/// claiming to would have every cell worked out for each of them.
fn viewers<'a>(
    view: &'a WorldView,
    team: Team,
    all_vision: bool,
    map: &'a dotaoss_core::MapDef,
    rules: &dotaoss_proto::MatchRules,
) -> impl Iterator<Item = Viewer> + 'a {
    unit_viewers(view.units.iter(), team, all_vision, map, rules)
}

fn serves_team(side: Team, viewer: Team, all_vision: bool) -> bool {
    side == viewer
        || (all_vision && viewer != Team::Neutral && matches!(side, Team::Radiant | Team::Dire))
}

fn unit_viewers<'a>(
    units: impl Iterator<Item = &'a dotaoss_proto::UnitView> + 'a,
    team: Team,
    all_vision: bool,
    map: &'a dotaoss_core::MapDef,
    rules: &dotaoss_proto::MatchRules,
) -> impl Iterator<Item = Viewer> + 'a {
    let blockers = dotaoss_core::active_base_blockers(map, rules);
    let max_vis = Fixed::from_int(dotaoss_core::MAX_VISION);
    units
        .take(dotaoss_proto::limits::MAX_VIEW_UNITS)
        .flat_map(move |unit| {
            let pit_blind = crate::unit_definition(map, unit).is_some_and(|def| def.pit_blind)
                || unit.kind == dotaoss_proto::UnitKind::Courier;
            let own = if serves_team(unit.team, team, all_vision) {
                let rad = dotaoss_core::pit_vision(
                    unit.vision_radius.unwrap_or(Fixed::ZERO),
                    pit_blind,
                    unit.pos,
                    map.boss_zones,
                )
                .min(max_vis);
                (rad > Fixed::ZERO).then(|| Viewer {
                    from: unit.pos,
                    radius: rad,
                    flying: unit_has_flying_vision(unit),
                    cone: dotaoss_core::SightCone::from_unit(unit),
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
                    radius: Fixed::from_int(dotaoss_core::BASE_BLOCKER_VISION),
                    flying: false,
                    cone: None,
                }),
        )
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
        // Make east half (x >= GRID_CELLS/2) cliff tier 2 (passable bit 0x80 | tier 2 = 0x82).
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
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: rules::GRID_CELLS as u32,
            terrain_rle: rle,
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks: vec![
                Pick {
                    slot: SlotId(0),
                    team: Team::Radiant,
                    hero: HeroId::NIGHT_STALKER,
                },
                Pick {
                    slot: SlotId(1),
                    team: Team::Dire,
                    hero: HeroId::PUDGE,
                },
            ],
            shop: Vec::new(),
            fountains: [Vec2::ZERO; 2],
            secret_shops: Vec::new(),
            neutral_items: false,
            cheats: true,
            catalogue: dotaoss_core::Catalogue::FULL.prefix(),
            rules: dotaoss_proto::MatchRules {
                pregame_ticks: 0,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..dotaoss_core::rules_for(MapId(0), RulePreset::SoloMid)
            },
        };
        MatchGeometry::new(&info).expect("valid match geometry")
    }

    fn unit_at(id: u32, team: Team, pos: Vec2, vision: i32) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            deny: None,
            barriers: Vec::new(),
            id: EntityId {
                idx: id,
                generation: 1,
            },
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
            attack_time: 1700,
            attack_point: 300,
            attack_speed: 100,
            attack_speed_fraction: 0,
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            vision_radius: Some(Fixed::from_int(vision)),
            true_sight_radius: Some(Fixed::ZERO),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(HeroId::NIGHT_STALKER),
            owner: Some(SlotId(0)),
            level: 6,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            town_portal: None,
            neutral_creep: None,
            cast: None,
            queue: Vec::new(),
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            ability_layout_epoch: 0,
            active_item: None,
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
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

        // 1. Ground hero on low ground cannot see uphill.
        let mut rad = unit_at(1, Team::Radiant, low, 1000);
        let mut view = WorldView {
            tick: 1,
            units: vec![rad.clone()],
            ..Default::default()
        };
        assert!(!ground.sees(&view, Team::Radiant, high));

        rad.statuses.bits |= dotaoss_proto::StatusFlags::FLYING_VISION;
        view.units[0] = rad;
        assert!(
            ground.sees(&view, Team::Radiant, high),
            "flying vision (Dark Ascension) must see uphill across a cliff"
        );

        // 3. all_vision lets Radiant see points visible to Dire.
        let dire = unit_at(2, Team::Dire, far_dire, 800);
        view.units.push(dire);
        assert!(!ground.sees(&view, Team::Radiant, far_dire));
        view.cheats = Some(CheatSwitches {
            all_vision: true,
            creeps: true,
            free_spells: false,
            towers: true,
        });
        assert!(
            ground.sees(&view, Team::Radiant, far_dire),
            "all_vision must expose both teams' sight"
        );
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
        let mut info = MatchInfo {
            match_id: 2,
            map: MapId(0),
            tick_rate: 30,
            trees: vec![
                Vec2::from_ints(8000, 8000),
                Vec2::from_ints(8128, 8000),
                Vec2::from_ints(8256, 8000),
                Vec2::from_ints(9500, 9500),
            ],
            terrain_cells: rules::GRID_CELLS as u32,
            terrain_rle: vec![((rules::GRID_CELLS * rules::GRID_CELLS) as u16, 0x80u8)],
            opaque_cells: vec![(120, 120)],
            mode: TickMode::Lockstep,
            picks: vec![
                Pick {
                    slot: SlotId(0),
                    team: Team::Radiant,
                    hero: HeroId::NIGHT_STALKER,
                },
                Pick {
                    slot: SlotId(1),
                    team: Team::Dire,
                    hero: HeroId::PUDGE,
                },
            ],
            shop: Vec::new(),
            fountains: [Vec2::ZERO; 2],
            secret_shops: Vec::new(),
            neutral_items: false,
            cheats: false,
            catalogue: dotaoss_core::Catalogue::FULL.prefix(),
            rules: dotaoss_core::rules_for(MapId(0), RulePreset::SoloMid),
        };
        let total_cells = rules::GRID_CELLS * rules::GRID_CELLS;
        let mut rle = Vec::new();
        let mut remaining = total_cells;
        while remaining > 0 {
            let chunk = remaining.min(usize::from(u16::MAX));
            rle.push((chunk as u16, 0x80u8));
            remaining -= chunk;
        }
        info.terrain_rle = rle;
        let statics = MatchGeometry::new(&info).expect("geometry");
        let mut cache = None;
        let steps: &[(&[u32], &[Vec2])] = &[
            (&[], &[]),
            (&[1], &[]),
            (&[0, 1], &[Vec2::from_ints(8128, 8064)]),
            (
                &[0],
                &[Vec2::from_ints(8128, 8064), Vec2::from_ints(9500, 9564)],
            ),
            (&[2, 3], &[]),
            (&[], &[]),
        ];
        for &(felled, planted) in steps {
            SightGround::refresh_forest(&mut cache, &statics, felled, planted);
            let incremental = cache.as_ref().expect("cached");
            let full = SightGround::lay_forest(&statics, felled, planted).expect("full");
            assert_eq!(
                incremental.block, full.block,
                "felled={felled:?} planted={planted:?}"
            );
        }
    }
}
