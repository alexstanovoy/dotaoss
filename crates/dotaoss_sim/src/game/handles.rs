//! The names each side knows the entities it is told of by.
//!
//! Delegates per-side handle aliasing, ChaCha8 handle shuffling, and disguise rotation to
//! [`dotaoss_core::projection::SideHandles`], seeded from [`MatchConfig::projection_key`], so
//! live team feeds and projected replay feeds use the exact same handle bijection.

use core::fmt;

use dotaoss_core::disclosure::{
    CachedHeroSheet, EffectKeyMap, ZoneKeyMap, apply_cached_hero_sheet,
};
use dotaoss_core::projection::{DisguiseGroup, ProjectionKey, SWEEP_TICKS, Side, SideHandles};
use dotaoss_proto::{Cheat, EntityId, EventKind, Order, SlotOrder, Team, WorldView};

use super::project::ProjectScratch;

use crate::game::systems::cadence::{beats, period_of};
use crate::game::{MatchConfig, World};

/// An order in the simulation's handles. Only [`Handles::heard`] makes one, so no name a peer sent is ever taken for the
/// simulation's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub struct HeardOrder {
    unit: Option<EntityId>,
    order: Order,
}

impl HeardOrder {
    /// The unit it is for; its seat's own hero when it names none.
    pub const fn unit(&self) -> Option<EntityId> {
        self.unit
    }

    pub const fn order(&self) -> Order {
        self.order
    }
}

/// A cheat in the simulation's handles, as [`HeardOrder`] is an order. Only [`Handles::heard_cheat`] makes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub struct HeardCheat {
    unit: Option<EntityId>,
    cheat: Cheat,
}

impl HeardCheat {
    pub const fn unit(&self) -> Option<EntityId> {
        self.unit
    }

    pub const fn cheat(&self) -> Cheat {
        self.cheat
    }
}

#[derive(Clone, Default)]
struct SheetScratch(ProjectScratch);

impl fmt::Debug for SheetScratch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SheetScratch(..)")
    }
}

/// The names of every side that has seats.
#[derive(Clone, Debug)]
pub struct Handles {
    key: ProjectionKey,
    sides: [SideHandles; 2],
    effect_keys: [EffectKeyMap; 2],
    zone_keys: [ZoneKeyMap; 2],
    prev_visible: [Vec<EntityId>; 2],
    curr_visible: [Vec<EntityId>; 2],
    curr_own_units: [Vec<EntityId>; 2],
    /// Cached enemy-redacted hero sheets per active opposing disguising illusion, kept beside
    /// handles (outside simulation world state) and pruned every tick to living illusions.
    illusion_sheets: [Vec<(EntityId, CachedHeroSheet)>; 2],
    /// Disguising illusions already observed on prior ticks so a standing sheetless illusion is
    /// never treated as newly born and backfilled from a fogged hero later.
    known_illusions: Vec<EntityId>,
    /// Reusable projection scratch for hero-sheet caching so illusion churn allocates nothing.
    sheet_scratch: SheetScratch,
    /// Every hero with illusions of it standing, as of the tick last told.
    disguised: Vec<DisguiseGroup>,
    /// Disguise-group bodies that were disguised on the previous tick and despawned on this tick.
    vanished_disguise_bodies: Vec<(Team, EntityId)>,
    /// The tick `disguised` was learned on.
    disguised_at: Option<u32>,
}

impl Handles {
    /// No names given yet, for a match whose world is as it was set up,
    /// before its first tick.
    pub fn new(cfg: &MatchConfig, world: &World) -> Handles {
        let key = cfg.projection_key();
        let founding = world
            .entities
            .iter()
            .map(|entity| entity.index().0 + 1)
            .max()
            .unwrap_or(0);
        let mut known_illusions = Vec::new();
        for (entity, _) in world.illusion.iter() {
            if world.entities.contains(entity) && world.shows_as(entity) != entity {
                known_illusions.push(crate::game::wire_id(entity));
            }
        }
        Handles {
            key,
            sides: [
                SideHandles::new(Team::Radiant, key, founding),
                SideHandles::new(Team::Dire, key, founding),
            ],
            effect_keys: [EffectKeyMap::default(), EffectKeyMap::default()],
            zone_keys: [ZoneKeyMap::default(), ZoneKeyMap::default()],
            prev_visible: [Vec::new(), Vec::new()],
            curr_visible: [Vec::new(), Vec::new()],
            curr_own_units: [Vec::new(), Vec::new()],
            illusion_sheets: [Vec::new(), Vec::new()],
            known_illusions,
            sheet_scratch: SheetScratch::default(),
            disguised: Vec::new(),
            vanished_disguise_bodies: Vec::new(),
            disguised_at: None,
        }
    }

    /// Independent 256-bit key seeding both sides' handle shuffle streams.
    #[inline]
    pub const fn key(&self) -> ProjectionKey {
        self.key
    }

    /// Read-only view of one side's shared [`SideHandles`] table.
    #[inline]
    pub fn side_handles(&self, side: Side) -> &SideHandles {
        &self.sides[side.index()]
    }

    fn side(&self, team: Team) -> Option<&SideHandles> {
        Side::from_team(team).map(|side| &self.sides[side.index()])
    }

    fn side_mut(&mut self, team: Team) -> Option<&mut SideHandles> {
        Side::from_team(team).map(|side| &mut self.sides[side.index()])
    }

    /// Puts a side's names into a view through its eyes, sorted again by
    /// them. A view of everything is left as it is.
    pub fn tell_view(&mut self, world: &World, view: &mut WorldView) {
        if view.viewer.is_some() {
            self.learn_disguises(world);
        }
        self.tell_view_as_learned(world, view);
    }

    /// Learns which heroes `world` shows disguised, for every side told of its tick:
    /// what disguises a hero is the world's, the same whichever side is told.
    pub fn learn_disguises(&mut self, world: &World) {
        if self.disguised_at != Some(world.tick) {
            self.vanished_disguise_bodies.clear();
            for group in &self.disguised {
                if !group.illusions.is_empty() || group.mischief {
                    if world.of_wire(group.hero).is_none() {
                        self.vanished_disguise_bodies.push((group.team, group.hero));
                    }
                    for &ill in &group.illusions {
                        if world.of_wire(ill).is_none() {
                            self.vanished_disguise_bodies.push((group.team, ill));
                        }
                    }
                }
            }
            self.disguised_at = Some(world.tick);
        }
        disguises_into(world, &mut self.disguised);
        self.known_illusions.retain(|ill| {
            self.disguised
                .iter()
                .any(|group| group.illusions.contains(ill))
        });
        let tick = dotaoss_proto::Tick::new(world.tick);
        let tick_rate = dotaoss_core::rules::TICKS_PER_SECOND;
        for side in [Side::Radiant, Side::Dire] {
            let viewer = side.team();
            let sheets = &mut self.illusion_sheets[side.index()];
            let mut idx = 0;
            while idx < sheets.len() {
                let ill = sheets[idx].0;
                let still_alive = self
                    .disguised
                    .iter()
                    .any(|group| group.team != viewer && group.illusions.contains(&ill));
                if still_alive {
                    idx += 1;
                } else {
                    let (_, mut dropped) = sheets.swap_remove(idx);
                    self.sheet_scratch.0.save_unit(&mut dropped.body);
                }
            }
            for group in &self.disguised {
                if group.team == viewer || group.illusions.is_empty() {
                    continue;
                }
                let Some(hero_entity) = world.of_wire(group.hero) else {
                    continue;
                };
                let hero_seen = world.shows(viewer, hero_entity)
                    && !world.mischief_disguises(Some(viewer), hero_entity);
                let is_new = |ill: EntityId| !self.known_illusions.contains(&ill);
                let has_new = group
                    .illusions
                    .iter()
                    .any(|&ill| !sheets.iter().any(|(id, _)| *id == ill) && is_new(ill));
                if !(hero_seen || has_new) {
                    for &ill in &group.illusions {
                        if let Some((_, sheet)) = sheets.iter_mut().find(|(id, _)| *id == ill) {
                            let (ill_mana, _, ill_regen, _) = world.of_wire(ill).map_or(
                                (0, 0, dotaoss_proto::Fixed::ZERO, dotaoss_proto::Fixed::ZERO),
                                |e| world.unit_shown_illusion_state(e),
                            );
                            sheet.advance_mana(ill_mana, ill_regen, tick, tick_rate);
                        }
                    }
                    continue;
                }
                let Some(mut template) = world.project_enemy_hero_sheet(
                    viewer,
                    hero_entity,
                    0,
                    dotaoss_proto::Fixed::ZERO,
                    &mut self.sheet_scratch.0,
                ) else {
                    continue;
                };
                for &ill in &group.illusions {
                    let (ill_mana, _, ill_regen, ill_evasion) = world.of_wire(ill).map_or(
                        (0, 0, dotaoss_proto::Fixed::ZERO, dotaoss_proto::Fixed::ZERO),
                        |e| world.unit_shown_illusion_state(e),
                    );
                    if let Some((_, sheet)) = sheets.iter_mut().find(|(id, _)| *id == ill) {
                        if hero_seen {
                            sheet.refresh_from_hero_ref(
                                &template,
                                ill_mana,
                                ill_regen,
                                ill_evasion,
                                tick,
                                tick_rate,
                            );
                        } else {
                            sheet.advance_mana(ill_mana, ill_regen, tick, tick_rate);
                        }
                    } else if hero_seen || is_new(ill) {
                        let buffers = self.sheet_scratch.0.take_sheet_buffers();
                        let fresh = CachedHeroSheet::from_template_with_buffers(
                            &template,
                            buffers,
                            ill_mana,
                            ill_evasion,
                            tick,
                        );
                        sheets.push((ill, fresh));
                    }
                }
                self.sheet_scratch.0.save_unit(&mut template.body);
            }
        }
        for group in &self.disguised {
            for &ill in &group.illusions {
                if !self.known_illusions.contains(&ill) {
                    self.known_illusions.push(ill);
                }
            }
        }
    }

    /// [`Handles::tell_view`] with the disguises [`Handles::learn_disguises`] learned
    /// of the same world, left as it was since.
    pub fn tell_view_as_learned(&mut self, world: &World, view: &mut WorldView) {
        let Some(viewer) = view.viewer else {
            return;
        };
        assert_eq!(
            self.disguised_at,
            Some(world.tick),
            "a view is told with the disguises of its own tick"
        );
        let Some(side_idx) = Side::from_team(viewer).map(Side::index) else {
            return;
        };
        self.zone_keys[side_idx].remap_zones(&mut view.ground_zones);
        let sheets = &self.illusion_sheets[side_idx];
        if !sheets.is_empty() {
            for unit in &mut view.units {
                if unit.team == viewer {
                    continue;
                }
                let Some((_, sheet)) = sheets.iter().find(|(id, _)| *id == unit.id) else {
                    continue;
                };
                let Some(entity) = world.of_wire(unit.id) else {
                    continue;
                };
                let shown = world.shows_as(entity);
                if shown == entity {
                    continue;
                }
                if world.shows(viewer, shown) && !world.mischief_disguises(Some(viewer), shown) {
                    let (ill_mana, ill_max_mana, _, _) = world.unit_shown_illusion_state(entity);
                    unit.mana = sheet.shown_mana(ill_mana, ill_max_mana);
                    continue;
                }
                let (actual_speed, actual_point_ms) = world
                    .stats
                    .get(entity)
                    .map_or((unit.attack_speed, 0), |stats| {
                        (stats.attack_speed, stats.attack_point)
                    });
                apply_cached_hero_sheet(unit, view.tick, actual_speed, actual_point_ms, sheet);
            }
        }
        core::mem::swap(
            &mut self.prev_visible[side_idx],
            &mut self.curr_visible[side_idx],
        );
        self.curr_visible[side_idx].clear();
        self.curr_visible[side_idx].extend(view.units.iter().map(|u| u.id));
        self.curr_visible[side_idx].sort_unstable();
        self.curr_own_units[side_idx].clear();
        self.curr_own_units[side_idx].extend(
            view.units
                .iter()
                .filter(|u| u.team == viewer || u.own.is_some())
                .map(|u| u.id),
        );
        self.curr_own_units[side_idx].sort_unstable();
        let side = &mut self.sides[side_idx];
        let view_tick = view.tick.index();
        if beats(view_tick, period_of(SWEEP_TICKS)) {
            side.sweep(view_tick, |entity| world.of_wire(entity).is_some());
        }
        side.unmask(&self.disguised, |id| {
            world.of_wire(id).is_some_and(|e| world.shows(viewer, e))
        });
        side.scrub_disguised_effect_casters(&mut view.units);
        side.rename(view_tick, |visit| view.visit_ids(visit));
        side.scrub_stale_projectile_sources(&mut view.projectiles);
        side.scrub_stale_tether_sources(&mut view.tethers);
        view.canonicalize_after_rename();
        self.effect_keys[side_idx].remap_units(&mut view.units);
    }

    /// Puts a side's names into the events it is told of on a tick, after
    /// the view of that tick.
    pub fn tell_events(&mut self, team: Team, tick: u32, events: &mut [EventKind]) {
        if let Some(side) = self.side_mut(team) {
            side.rename(tick, |visit| {
                events.iter_mut().for_each(|e| e.visit_ids(visit))
            });
        }
    }

    /// Puts a side's names into the orders it is told of on a tick, after
    /// the view of that tick.
    pub fn tell_orders(&mut self, team: Team, tick: u32, orders: &mut [SlotOrder]) {
        if let Some(side) = self.side_mut(team) {
            side.rename(tick, |visit| {
                orders.iter_mut().for_each(|given| given.visit_ids(visit))
            });
        }
    }

    /// The visible disguising illusions a side is told of standing for the hero behind a
    /// [`EventKind::LevelUp`] of the other side's, as of the tick last told.
    pub fn illusions_of(&self, team: Team, hero: EntityId) -> &[EntityId] {
        self.side(team).map_or(&[], |side| side.illusions_of(hero))
    }

    /// Whether `id` belongs to an opposing disguise group that `team` has actually seen
    /// (including a body that vanished on this tick from a seen disguise group).
    pub fn is_exposed_disguise_body(&self, team: Team, id: EntityId) -> bool {
        let Some(side) = self.side(team) else {
            return false;
        };
        side.is_exposed_disguise_body(id)
            || (side.was_exposed_disguise_body(id)
                && self
                    .vanished_disguise_bodies
                    .iter()
                    .any(|&(body_team, body_id)| body_team != team && body_id == id))
    }

    /// Whether `id` belonged to an opposing disguise group that `team` had seen on the prior tick.
    pub fn was_exposed_disguise_body(&self, team: Team, id: EntityId) -> bool {
        self.side(team)
            .is_some_and(|side| side.was_exposed_disguise_body(id))
    }

    /// Whether `id` was present in `team`'s view on the prior tick.
    pub fn was_visible(&self, team: Team, id: EntityId) -> bool {
        Side::from_team(team)
            .is_some_and(|side| self.prev_visible[side.index()].binary_search(&id).is_ok())
    }

    /// Whether `id` is controlled by `team` on the current tick.
    pub fn is_own_unit(&self, team: Team, id: EntityId) -> bool {
        Side::from_team(team)
            .is_some_and(|side| self.curr_own_units[side.index()].binary_search(&id).is_ok())
    }

    /// Whether `hero` is an opposing hero whose active disguise `team` has seen.
    pub fn is_exposed_disguised_hero(&self, team: Team, hero: EntityId) -> bool {
        self.side(team)
            .is_some_and(|side| side.is_exposed_disguised_hero(hero))
    }

    /// Whether `hero` is an opposing hero whose active Mischief disguise `team` has seen.
    pub fn is_exposed_mischief(&self, team: Team, hero: EntityId) -> bool {
        self.side(team)
            .is_some_and(|side| side.is_exposed_mischief(hero))
    }

    /// An order a seat of a side gave, in the simulation's handles. A name
    /// the side was never given, or no longer holds, names nothing.
    pub fn heard(&self, side: Side, unit: Option<EntityId>, order: Order) -> HeardOrder {
        let (unit, order) = self
            .side_handles(side)
            .translate_incoming_order(unit, order);
        HeardOrder { unit, order }
    }

    /// A cheat a seat of a side gave, in the simulation's handles.
    pub fn heard_cheat(&self, side: Side, unit: Option<EntityId>, cheat: Cheat) -> HeardCheat {
        let (unit, cheat) = self
            .side_handles(side)
            .translate_incoming_cheat(unit, cheat);
        HeardCheat { unit, cheat }
    }

    /// A line a seat of a side said, in the simulation's handles: a name the
    /// side was never given, or no longer holds, names nothing.
    pub fn heard_line(&self, side: Side, line: &mut dotaoss_proto::Line) {
        self.side_handles(side).translate_incoming_line(line);
    }

    /// The name a side was given for an entity, if it was told of it.
    pub fn name_of(&self, team: Team, entity: EntityId) -> Option<EntityId> {
        self.side(team)?.name_of(entity)
    }
}

/// Every hero with illusions of it standing in `world`, or disguised by
/// Mischief, and their illusions, in slot order, into `disguised`.
fn disguises_into(world: &World, disguised: &mut Vec<DisguiseGroup>) {
    disguised.clear();
    for (entity, illusion) in world.illusion.iter() {
        if !world.entities.contains(entity) || world.shows_as(entity) == entity {
            continue;
        }
        let Some(&team) = world.team.get(illusion.of) else {
            continue;
        };
        if world.team.get(entity) != Some(&team) {
            continue;
        }
        let hero = crate::game::wire_id(illusion.of);
        match disguised.iter_mut().find(|disguise| disguise.hero == hero) {
            Some(disguise) => {
                disguise.illusions.push(crate::game::wire_id(entity));
                disguise.newest = disguise.newest.max(illusion.made);
            }
            None => disguised.push(DisguiseGroup {
                team,
                hero,
                illusions: vec![crate::game::wire_id(entity)],
                newest: illusion.made,
                mischief: false,
            }),
        }
    }
    for (entity, _) in world.hero.iter() {
        if !world.entities.contains(entity) {
            continue;
        }
        let Some(&team) = world.team.get(entity) else {
            continue;
        };
        let enemy = match team {
            Team::Radiant => Team::Dire,
            Team::Dire => Team::Radiant,
            Team::Neutral | Team::Demo => continue,
        };
        if !world.mischief_disguises(Some(enemy), entity) {
            continue;
        }
        let hero = crate::game::wire_id(entity);
        match disguised.iter_mut().find(|disguise| disguise.hero == hero) {
            Some(disguise) => disguise.mischief = true,
            None => disguised.push(DisguiseGroup {
                team,
                hero,
                illusions: Vec::new(),
                newest: 0,
                mischief: true,
            }),
        }
    }
}
