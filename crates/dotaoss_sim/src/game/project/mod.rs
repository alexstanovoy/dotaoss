//! The world as a side is allowed to see it.

mod ability;
mod bar_swap;
mod effect;
mod event;
mod item;
mod missile;
mod motion;
mod player;
mod unit;
mod zone;

use dotaoss_core::rules;
use dotaoss_proto::{
    AbilityId, AbilityView, EffectView, Fixed, Order, PlayerView, Team, Tick, UnitKind, UnitView,
    WorkshopCastability, WorkshopCastabilityView, WorldView,
};

use crate::game::systems::visibility::SideEyes;
use crate::game::{Entity, World};
use crate::profile::Phase;
use unit::DenyScan;

pub use ability::slot_shown;
#[cfg(any(test, feature = "testing"))]
pub use ability::test_every_upgrade;
pub use dotaoss_proto::recyclable_buffer;

const _: () = assert!(rules::TOWN_PORTAL_SLOT < u32::BITS as usize);
const _: () = assert!(dotaoss_proto::MAX_ABILITY_SLOTS <= u8::BITS as usize);
// Whatever part of a book is off the bar, its own side is told all of it. The few abilities a hero
// may hold beside its book fit as well: its bar shows more of the book than that.
const _: () = assert!(crate::game::MAX_BOOK_ENTRIES <= dotaoss_proto::MAX_HIDDEN_ABILITIES);

/// The handle as it travels on the wire.
pub fn wire_id(entity: Entity) -> dotaoss_proto::EntityId {
    dotaoss_proto::EntityId::new(entity.index().0, entity.generation().0.get())
}

impl World {
    pub fn view(&self, team: Team) -> WorldView {
        self.project(Some(team))
    }

    /// The whole world, for spectators and the replay.
    pub fn view_full(&self) -> WorldView {
        self.project(None)
    }

    /// Everything a viewer is allowed to be told. `None` holds nothing back.
    fn project(&self, viewer: Option<Team>) -> WorldView {
        let mut view = WorldView::default();
        self.project_into(viewer, &mut view, &mut ProjectScratch::default(), None);
        view
    }

    pub fn project_into(
        &self,
        viewer: Option<Team>,
        view: &mut WorldView,
        scratch: &mut ProjectScratch,
        workshop: Option<&mut WorkshopCastabilityView>,
    ) {
        let _profile = self.scope(Phase::Projection);
        let eyes = self.use_gathered_eyes(std::mem::take(&mut scratch.eyes));
        // The entity pass writes the fields ignored by the pattern below.
        self.project_entities(viewer, view, scratch, workshop);
        let WorldView {
            tick,
            viewer: viewed_as,
            units,
            projectiles: _,
            players,
            felled_trees,
            planted_trees,
            loot: _,
            aggro: _,
            order_delays,
            skipped_ticks,
            stock,
            talents,
            teleports,
            glyphs,
            clock,
            scores,
            runes: _,
            pools,
            lairs,
            tethers: _,
            cheats,
            predicted_power_rune,
            relocate_warnings,
            ground_zones,
            portals,
            sights,
            pause,
            scans,
            later,
        } = view;
        *tick = Tick::new(self.tick);
        *viewed_as = viewer;
        talents.clear();
        talents.extend(self.project_talents(viewer));
        self.project_players(viewer, players, &mut scratch.ability_slots);
        self.project_scans(viewer, scans);
        self.project_forest(viewer, felled_trees, planted_trees);
        order_delays.clear();
        skipped_ticks.clear();
        stock.clear();
        stock.extend(self.project_stock(viewer));
        teleports.clear();
        teleports.extend(self.teleport_view_rows(viewer));
        glyphs.clear();
        glyphs.extend(self.glyph_views(viewer));
        *clock = self.project_match_clock();
        *scores = self.project_scores();
        self.project_pools(viewer, pools);
        lairs.clear();
        lairs.extend(self.project_lairs(viewer));
        *predicted_power_rune = self
            .knows_prognostications(viewer)
            .then(|| self.predicted_power_rune())
            .flatten();
        relocate_warnings.clear();
        relocate_warnings.extend(self.relocate_warnings());
        self.project_ground_zones(viewer, ground_zones);
        self.project_portals(viewer, portals);
        self.project_sights(viewer, sights);
        *pause = self.pause;
        *cheats = self.project_cheats();
        scratch.raw_later.clear();
        if viewer.is_none() {
            scratch.raw_later.extend(
                self.extra_teleport_view_rows()
                    .map(dotaoss_proto::LaterFact::ExtraTeleport),
            );
        }
        for unit in units.iter() {
            let Some(entity) = self.of_wire(unit.id) else {
                continue;
            };
            if self.mischief_disguises(viewer, entity) {
                continue;
            }
            if unit
                .action
                .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::Channel)
                && let Some((total, resisted_by)) = self.channel_total_info(entity)
            {
                let resisted_by = resisted_by.map(wire_id);
                if resisted_by.is_none_or(|id| units.binary_search_by_key(&id, |u| u.id).is_ok()) {
                    scratch
                        .raw_later
                        .push(dotaoss_proto::LaterFact::ChannelTotal {
                            unit: unit.id,
                            total: dotaoss_proto::Ticks::new(total),
                            resisted_by,
                        });
                }
            }
            let aoe = self.aoe_bonus(entity);
            let aoe_units = Fixed {
                raw: Fixed::from_int(aoe.units)
                    .raw
                    .saturating_add(aoe.fraction.raw),
            };
            if aoe_units != Fixed::ZERO || aoe.pct != 0 {
                scratch.raw_later.push(dotaoss_proto::LaterFact::AoeBonus {
                    unit: unit.id,
                    team: unit.team,
                    units: aoe_units,
                    pct: aoe.pct,
                });
            }
        }
        dotaoss_core::visibility::project_later_facts(
            viewer,
            &scratch.raw_later,
            later,
            |at| viewer.is_none_or(|team| self.can_see_point(team, at)),
            |id| units.binary_search_by_key(&id, |unit| unit.id).is_ok(),
        );
        later.truncate(dotaoss_proto::limits::MAX_LATER_FACTS);
        scratch.eyes = eyes.give_back();
        debug_assert!(within_limits(view), "a view past the protocol's bounds");
    }

    fn project_entities(
        &self,
        viewer: Option<Team>,
        view: &mut WorldView,
        scratch: &mut ProjectScratch,
        mut workshop: Option<&mut WorkshopCastabilityView>,
    ) {
        if view.units.capacity() == 0 {
            view.units.reserve_exact(self.entities.len());
        }
        view.projectiles.clear();
        view.loot.clear();
        view.runes.clear();
        view.aggro.clear();
        view.tethers.clear();
        debug_assert!(scratch.sheets.is_empty(), "sheets of an earlier projection");
        self.prepare_deny_scan(viewer, &mut scratch.deny_scan);
        let mut written = 0;
        for entity in self.entities.iter() {
            self.project_entity(viewer, entity, view, scratch, &mut workshop, &mut written);
        }
        let synthetic_start = view.projectiles.len();
        self.project_invoker_fronts(viewer, &mut view.projectiles);
        self.project_clinkz_waves(viewer, &mut view.projectiles);
        self.project_muerta_tree_shots(
            viewer,
            missile::INVOKER_FRONT_ID_BASE | (1 << 30),
            &mut view.projectiles,
        );
        view.projectiles[synthetic_start..].sort_by_key(|shot| shot.id);
        for mut unused in view.units.drain(written..) {
            scratch.save(&mut unused);
        }
        scratch.forget_sheets();
        bound_entities(viewer, view, &mut scratch.bound_ids);
        if let Some(workshop) = workshop {
            workshop.units.retain(|(id, _)| view.unit(*id).is_some());
        }
    }

    fn project_entity(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        view: &mut WorldView,
        scratch: &mut ProjectScratch,
        workshop: &mut Option<&mut WorkshopCastabilityView>,
        written: &mut usize,
    ) {
        if !self.snapshot_revealed(entity) {
            return;
        }
        if let (Some(hook), Some(at)) = (self.hook.get(entity), self.pos(entity)) {
            for side in [Team::Radiant, Team::Dire] {
                if viewer.is_none_or(|viewer| viewer == side) {
                    view.tethers
                        .extend(self.project_tether(entity, hook, at, side));
                }
            }
        }
        let seen = self.viewer_sees(viewer, entity);
        if !(seen || self.own_to(viewer, entity)) {
            return;
        }
        let observe = workshop.is_some() && seen && viewer.as_ref() != self.team.get(entity);
        if let Some((unit, castability)) = self.told_unit(
            viewer,
            entity,
            view.units.get_mut(*written),
            scratch,
            observe,
        ) {
            if let Some(workshop) = workshop.as_deref_mut()
                && castability != WorkshopCastability::default()
            {
                workshop.units.push((unit.id, castability));
            }
            view.aggro
                .extend(self.project_aggro(viewer, entity, unit.kind));
            if let Some(previous) = view.units.get_mut(*written) {
                *previous = unit;
            } else {
                view.units.push(unit);
            }
            *written += 1;
        }
        view.projectiles
            .extend(self.project_projectile(viewer, entity));
        if seen {
            view.loot.extend(self.project_loot(viewer, entity));
            view.runes.extend(self.project_rune(viewer, entity));
        }
    }

    /// Whether a viewer is shown an entity. `None` sees everything.
    fn viewer_sees(&self, viewer: Option<Team>, entity: Entity) -> bool {
        viewer.is_none_or(|team| {
            let own = self.own_to(Some(team), entity);
            if !own && self.fiends_gate_at(entity).is_some() {
                return self
                    .pos(entity)
                    .is_some_and(|at| self.can_see_point(team, at));
            }
            (own || !self
                .def
                .get(entity)
                .is_some_and(|def| dotaoss_core::is_remnant(def.0)))
                && self.shows(team, entity)
        })
    }

    /// Whether an entity is of a viewer's own side, or of a seat the viewer's players order as
    /// their own (a cheat-created hero of the other side), which is told in full wherever it
    /// stands: a unit one drives is never lost to the fog.
    fn own_to(&self, viewer: Option<Team>, entity: Entity) -> bool {
        viewer.is_some_and(|team| {
            self.team.get(entity) == Some(&team) || self.driven_from(team, entity)
        })
    }

    pub fn snapshot_revealed(&self, entity: Entity) -> bool {
        self.reveal_at_tick
            .get(entity)
            .is_none_or(|&tick| self.tick >= tick)
    }

    /// Whether a viewer's units carry this entity.
    pub fn carried(&self, viewer: Option<Team>, entity: Entity) -> bool {
        self.entities.contains(entity)
            && self.snapshot_revealed(entity)
            && (self.viewer_sees(viewer, entity) || self.own_to(viewer, entity))
            && !self.mischief_hides_unit(viewer, entity)
            && self.kind.contains(entity)
            && (self.transform.contains(entity) || self.specialist_substituted(entity))
            && self.stats.contains(entity)
    }

    /// Which sides' views hold an entity: told in the view of everything
    /// alone, from the very rule a side's view is made by. `own_shown` for
    /// what a side's view holds of its own whether it sees it or not.
    fn seen_by_sides(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        own_shown: bool,
    ) -> Option<dotaoss_proto::SeenBy> {
        if viewer.is_some() {
            return None;
        }
        let held = |team| {
            self.viewer_sees(Some(team), entity) || (own_shown && self.own_to(Some(team), entity))
        };
        Some(dotaoss_proto::SeenBy {
            radiant: held(Team::Radiant),
            dire: held(Team::Dire),
        })
    }
}

#[derive(Clone, Default)]
pub struct ProjectScratch {
    units: Vec<UnitBuffers>,
    ability_slots: Vec<usize>,
    spare_bars: Vec<Vec<AbilityId>>,
    spare_deny_issuers: Vec<Vec<dotaoss_proto::EntityId>>,
    bound_ids: Vec<dotaoss_proto::EntityId>,
    raw_later: Vec<dotaoss_proto::LaterFact>,
    deny_scan: DenyScan,
    /// What sees for each side in the view being projected.
    eyes: SideEyes,
    /// The sheet each hero lends its illusions in the view being projected, by hero, in
    /// the order first asked for; empty between projections.
    sheets: Vec<(Entity, Option<Sheet>)>,
}

/// A hero's visible sheet, with its abilities and items held apart to reuse recipient buffers.
#[derive(Clone)]
struct Sheet {
    body: UnitView,
    abilities: Vec<AbilityView>,
    items: Vec<Option<dotaoss_proto::ItemView>>,
    castability: WorkshopCastability,
}

impl ProjectScratch {
    #[cfg(any(test, feature = "testing"))]
    pub fn pooled_units(&self) -> usize {
        self.units.len()
    }

    /// Lets go of the sheets of a finished projection, keeping their storage.
    fn forget_sheets(&mut self) {
        let mut sheets = core::mem::take(&mut self.sheets);
        for (_, sheet) in sheets.drain(..) {
            if let Some(Sheet {
                mut body,
                abilities,
                items,
                castability: _,
            }) = sheet
            {
                body.abilities = abilities;
                body.items = items;
                self.save(&mut body);
            }
        }
        self.sheets = sheets;
    }

    fn save(&mut self, unit: &mut UnitView) {
        if self.units.len() >= dotaoss_proto::limits::MAX_VIEW_UNITS || !unit.buffers_fit() {
            return;
        }
        let buffers = UnitBuffers::take(unit);
        if buffers.abilities.capacity() > 0
            || buffers.items.capacity() > 0
            || buffers.effects.capacity() > 0
            || buffers.barriers.capacity() > 0
            || buffers.queue.capacity() > 0
            || buffers.hidden_abilities.capacity() > 0
            || buffers.deny_issuers.capacity() > 0
        {
            self.units.push(buffers);
        }
    }

    /// Returns a unit's reusable `Vec` storage back to this scratch pool.
    pub(crate) fn save_unit(&mut self, unit: &mut UnitView) {
        self.save(unit);
    }

    /// Pops reusable `(abilities, items, effects, barriers)` buffers for a cached hero sheet.
    pub(crate) fn take_sheet_buffers(&mut self) -> dotaoss_core::disclosure::SheetBuffers {
        self.units
            .pop()
            .map_or_default(|b| dotaoss_core::disclosure::SheetBuffers {
                abilities: b.abilities,
                items: b.items,
                effects: b.effects,
                barriers: b.barriers,
            })
    }
}

/// Only the owned allocations; every value is written anew before publication.
#[derive(Clone, Default)]
struct UnitBuffers {
    abilities: Vec<AbilityView>,
    hidden_abilities: Vec<AbilityView>,
    items: Vec<Option<dotaoss_proto::ItemView>>,
    effects: Vec<EffectView>,
    barriers: Vec<dotaoss_proto::BarrierView>,
    queue: Vec<Order>,
    deny_issuers: Vec<dotaoss_proto::EntityId>,
}

impl UnitBuffers {
    fn take(unit: &mut UnitView) -> Self {
        let mut deny_issuers = match unit.take_deny() {
            Some(dotaoss_proto::DenyEligibility::Only(issuers)) => issuers,
            _ => Vec::new(),
        };
        deny_issuers.clear();
        let mut hidden_abilities = unit
            .hidden_abilities_mut()
            .map_or_else(Vec::new, core::mem::take);
        hidden_abilities.clear();
        Self {
            abilities: core::mem::take(&mut unit.abilities),
            hidden_abilities,
            items: core::mem::take(&mut unit.items),
            effects: core::mem::take(&mut unit.effects),
            barriers: core::mem::take(&mut unit.barriers),
            queue: unit.queue_mut().map_or_else(Vec::new, core::mem::take),
            deny_issuers,
        }
    }

    fn put_into(self, unit: &mut UnitView) {
        unit.abilities = self.abilities;
        unit.set_hidden_abilities(self.hidden_abilities);
        unit.items = self.items;
        unit.effects = self.effects;
        unit.barriers = self.barriers;
        unit.set_queue(self.queue);
    }
}

#[cfg(any(test, feature = "testing"))]
pub fn test_bound_entities(
    viewer: Option<Team>,
    view: &mut WorldView,
    ids: &mut Vec<dotaoss_proto::EntityId>,
) {
    bound_entities(viewer, view, ids);
}

fn bound_entities(
    viewer: Option<Team>,
    view: &mut WorldView,
    ids: &mut Vec<dotaoss_proto::EntityId>,
) {
    let WorldView {
        units,
        projectiles,
        loot,
        runes,
        aggro,
        tethers,
        ..
    } = view;
    let units_trimmed = keep_within_bounds(viewer, units);
    let loot_trimmed = loot.len() > dotaoss_proto::limits::MAX_SNAPSHOT_LOOT;
    loot.truncate(dotaoss_proto::limits::MAX_SNAPSHOT_LOOT);
    runes.truncate(dotaoss_proto::limits::MAX_SNAPSHOT_RUNES);
    if units_trimmed || loot_trimmed {
        ids.clear();
        ids.extend(units.iter().map(|unit| unit.id));
        let carried = |id| ids.binary_search(&id).is_ok();
        let target_kept =
            |id| carried(id) || loot.binary_search_by_key(&id, |item| item.id).is_ok();
        // A unit kept tells whom it fights only if that one is kept too: what it does stays
        // told, at whom does not, and no hold is told on nobody.
        aggro.retain(|entry| carried(entry.unit));
        for entry in aggro.iter_mut() {
            if entry.target.is_some_and(|target| !target_kept(target)) {
                entry.target = None;
                entry.held_for = None;
                entry.engaged = false;
            }
            entry.swing = entry.swing.filter(|swing| target_kept(swing.target));
        }
        projectiles
            .retain(|shot| shot.source.is_none_or(carried) && shot.target.is_none_or(target_kept));
        for unit in units.iter_mut() {
            if unit.host.is_some_and(|host| !carried(host)) {
                unit.host = None;
            }
            unit.retain_deny_issuers(carried);
            for effect in &mut unit.effects {
                effect.caster = effect.caster.filter(|caster| carried(*caster));
            }
        }
    }
    projectiles.truncate(dotaoss_proto::game_limits::MAX_PROJECTILES);
    tethers.truncate(dotaoss_proto::game_limits::MAX_TETHERS);
    for tether in tethers.iter_mut() {
        let carried = |id| units.binary_search_by_key(&id, |unit| unit.id).is_ok();
        tether.source = tether.source.filter(|id| carried(*id));
        if projectiles
            .binary_search_by_key(&tether.id, |p| p.id)
            .is_err()
        {
            tether.head = None;
        }
        if let Some(head) = &mut tether.head {
            head.caught = head.caught.filter(|id| carried(*id));
        }
    }
    debug_assert!(references_are_carried(view));
}

#[cfg(any(test, feature = "testing"))]
pub fn test_references_are_carried(view: &WorldView) -> bool {
    references_are_carried(view)
}

fn references_are_carried(view: &WorldView) -> bool {
    let WorldView {
        units,
        projectiles,
        loot,
        aggro,
        ..
    } = view;
    let carried = |id| units.binary_search_by_key(&id, |unit| unit.id).is_ok();
    let target_kept = |id| carried(id) || loot.binary_search_by_key(&id, |item| item.id).is_ok();
    aggro.iter().all(|entry| {
        carried(entry.unit)
            && entry.target.is_none_or(target_kept)
            && (!entry.engaged || entry.target.is_some())
            && entry.swing.is_none_or(|swing| target_kept(swing.target))
    }) && projectiles
        .iter()
        .all(|shot| shot.source.is_none_or(carried) && shot.target.is_none_or(target_kept))
        && units.iter().all(|unit| {
            unit.effects
                .iter()
                .all(|effect| effect.caster.is_none_or(carried))
                && match unit.deny() {
                    Some(dotaoss_proto::DenyEligibility::Only(issuers)) => {
                        !issuers.is_empty() && issuers.iter().all(|&id| carried(id))
                    }
                    _ => true,
                }
        })
}

pub fn prepare_recycled_view(view: &mut WorldView) -> bool {
    use dotaoss_proto::game_limits::*;
    if !(recyclable_buffer(&view.units, MAX_VIEW_UNITS)
        && recyclable_buffer(&view.projectiles, MAX_PROJECTILES)
        && recyclable_buffer(&view.players, MAX_SEATS)
        && recyclable_buffer(&view.felled_trees, MAX_STATIC_TREES)
        && recyclable_buffer(&view.planted_trees, MAX_PLANTED_TREES)
        && recyclable_buffer(&view.loot, MAX_SNAPSHOT_LOOT)
        && recyclable_buffer(&view.aggro, MAX_VIEW_UNITS)
        && recyclable_buffer(&view.order_delays, MAX_SEATS)
        && recyclable_buffer(&view.skipped_ticks, MAX_SKIPPED_TICKS)
        && recyclable_buffer(&view.stock, MAX_VIEW_STOCK)
        && recyclable_buffer(&view.talents, MAX_SEATS)
        && recyclable_buffer(&view.teleports, MAX_SEATS)
        && recyclable_buffer(&view.glyphs, MAX_SEATS)
        && recyclable_buffer(&view.scans, 2)
        && view
            .scans
            .iter()
            .all(|scan| recyclable_buffer(&scan.radars, MAX_SCAN_RADARS))
        && recyclable_buffer(&view.runes, MAX_SNAPSHOT_RUNES)
        && recyclable_buffer(&view.pools, MAX_LOTUS_POOLS)
        && recyclable_buffer(&view.lairs, MAX_LAIRS)
        && recyclable_buffer(&view.tethers, MAX_TETHERS)
        && recyclable_buffer(&view.relocate_warnings, MAX_RELOCATE_WARNINGS)
        && recyclable_buffer(&view.ground_zones, MAX_GROUND_ZONES_VIEW)
        && recyclable_buffer(&view.portals, dotaoss_proto::limits::MAX_PORTALS)
        && recyclable_buffer(&view.sights, dotaoss_proto::limits::MAX_SIGHTS)
        && recyclable_buffer(&view.later, dotaoss_proto::limits::MAX_LATER_FACTS)
        && view.units.iter().all(UnitView::buffers_fit)
        && view.players.iter().all(PlayerView::buffers_fit)
        && view
            .tethers
            .iter()
            .all(|tether| recyclable_buffer(&tether.spans, MAX_TETHER_SPANS)))
    {
        return false;
    }
    // Old event batches can own more allocations and are never refilled.
    for skipped in &mut view.skipped_ticks {
        skipped.events = Vec::new();
    }
    true
}

/// Whether every collection of the view is within the protocol's bounds
/// ([`dotaoss_proto::game_limits`]): what a client refuses a view for.
fn within_limits(view: &WorldView) -> bool {
    use dotaoss_proto::game_limits::*;
    view.units.len() <= MAX_VIEW_UNITS
        && view.projectiles.len() <= MAX_PROJECTILES
        && view.ground_zones.len() <= MAX_GROUND_ZONES_VIEW
        && view.tethers.len() <= MAX_TETHERS
        && view.relocate_warnings.len() <= MAX_RELOCATE_WARNINGS
        && view.players.len() <= MAX_SEATS
        && view.loot.len() <= MAX_SNAPSHOT_LOOT
        && view.runes.len() <= MAX_SNAPSHOT_RUNES
        && view.lairs.len() <= MAX_LAIRS
        && view.felled_trees.len() <= MAX_STATIC_TREES
        && view.planted_trees.len() <= MAX_PLANTED_TREES
        && view.portals.len() <= dotaoss_proto::limits::MAX_PORTALS
        && view.sights.len() <= dotaoss_proto::limits::MAX_SIGHTS
        && view.later.len() <= dotaoss_proto::limits::MAX_LATER_FACTS
        && view.stock.len() <= 2 * MAX_SHOP_ENTRIES
        && view.skipped_ticks.len() <= MAX_SKIPPED_TICKS
        && view.scans.len() <= 2
        && view
            .scans
            .iter()
            .all(|scan| scan.radars.len() <= MAX_SCAN_RADARS)
        && view.players.iter().all(|player| {
            player.neutral_offers().len() <= MAX_NEUTRAL_TIERS
                && player.neutral_offers().iter().all(|offer| {
                    offer.artifacts.len() <= MAX_NEUTRAL_ARTIFACTS
                        && offer.enchantments.len() <= MAX_NEUTRAL_ENCHANTMENTS
                })
        })
        && [
            view.order_delays.len(),
            view.talents.len(),
            view.teleports.len(),
            view.glyphs.len(),
        ]
        .into_iter()
        .all(|len| len <= MAX_SEATS)
        && view.units.iter().all(|unit| {
            unit.abilities.len() <= MAX_ABILITY_SLOTS
                && unit.hidden_abilities().len() <= MAX_HIDDEN_ABILITIES
                && unit.items.len() <= HERO_ITEM_SLOTS
                && unit.effects.len() <= MAX_EFFECTS_PER_UNIT
                && unit.queue().len() <= MAX_QUEUED_ORDERS
        })
}

/// Leaves out of `units` (sorted by handle) those past [`MAX_VIEW_UNITS`](dotaoss_proto::game_limits),
/// the same ones every time: heroes and couriers are kept first, then buildings, then the
/// viewer's side's units, then the others, each by handle. Whether any were left out: what named
/// them must then be left out too. A world grows that crowded only past what a match holds, but
/// a view past the bounds would be refused by every client, or not encode at all.
fn keep_within_bounds(viewer: Option<Team>, units: &mut Vec<UnitView>) -> bool {
    use dotaoss_proto::game_limits::{MAX_EFFECTS_PER_UNIT, MAX_VIEW_UNITS};
    for unit in units.iter_mut() {
        unit.truncate_own_buffers();
        unit.effects.truncate(MAX_EFFECTS_PER_UNIT);
    }
    if units.len() <= MAX_VIEW_UNITS {
        return false;
    }
    let rank = |unit: &UnitView| match unit.kind {
        UnitKind::Hero | UnitKind::Courier => 0,
        UnitKind::Tower | UnitKind::Ancient | UnitKind::Barracks | UnitKind::Fountain => 1,
        _ if Some(unit.team) == viewer => 2,
        _ => 3,
    };
    units.sort_by_key(|unit| (rank(unit), unit.id));
    units.truncate(MAX_VIEW_UNITS);
    units.sort_by_key(|unit| unit.id);
    true
}

/// A pool as a number to show: anything above zero shows as at least one
/// point.
fn shown(held: Fixed) -> i32 {
    if held > Fixed::ZERO {
        held.to_int().max(1)
    } else {
        held.to_int()
    }
}

/// A per-tick regeneration as points per second.
fn per_second_view(per_tick: Fixed) -> Fixed {
    Fixed {
        raw: per_tick.raw.saturating_mul(rules::TICKS_PER_SECOND as i32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Stats, Transform};
    use dotaoss_proto::{Angle, Vec2};

    fn standing_at(x: i32, y: i32) -> Transform {
        Transform {
            pos: Vec2::from_ints(x, y),
            facing: Angle::default(),
        }
    }

    /// A world where both sides see something, and a scout of Radiant.
    fn watched_world() -> (World, Entity) {
        let mut world = World::new(&crate::game::systems::kit_calls::STUB_KITS);
        let mut unit = |team, place, vision| {
            let unit = world.spawn();
            world.transform.insert(unit, place);
            world.team.insert(unit, team);
            let stats = Stats {
                vision: rules::units(vision),
                ..crate::game::systems::stats::empty_for_test()
            };
            world.stats.insert(unit, stats);
            unit
        };
        let scout = unit(Team::Radiant, standing_at(4_000, 4_000), 800);
        unit(Team::Radiant, standing_at(9_000, 9_000), 1_800);
        unit(Team::Dire, standing_at(5_500, 4_000), 1_200);
        world.add_fow_viewer(Team::Dire, Vec2::from_ints(12_000, 3_000), 500, 30);
        (world, scout)
    }

    /// What every side sees of a grid of points and of circles about them.
    fn sights(world: &World) -> Vec<bool> {
        let spots = (0..rules::MAP_SIZE).step_by(700);
        spots
            .clone()
            .flat_map(|x| spots.clone().map(move |y| Vec2::from_ints(x, y)))
            .flat_map(|at| [(at, 0), (at, 300)])
            .flat_map(|(at, radius)| {
                [Team::Radiant, Team::Dire, Team::Neutral]
                    .map(|team| world.can_see_circle(team, at, radius))
            })
            .collect()
    }

    #[test]
    fn eyes_gathered_for_a_view_see_what_the_world_shows_at_that_moment() {
        let (mut world, scout) = watched_world();
        let mut eyes = SideEyes::default();
        let mut seen = Vec::new();
        for place in [standing_at(4_000, 4_000), standing_at(15_000, 15_000)] {
            world.transform.insert(scout, place);
            let plain = sights(&world);
            let in_use = world.use_gathered_eyes(eyes);
            assert_eq!(sights(&world), plain);
            eyes = in_use.give_back();
            seen.push(plain);
        }
        assert!(seen[0].contains(&true) && seen[0].contains(&false));
        assert_ne!(seen[0], seen[1]);
    }

    #[test]
    fn eyes_gathered_for_a_view_are_gone_with_it() {
        let (mut world, scout) = watched_world();
        let far = standing_at(15_000, 15_000);
        let unfinished = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _in_use = world.use_gathered_eyes(SideEyes::default());
            assert!(!world.can_see_point(Team::Radiant, far.pos));
            panic!("a view that is never finished");
        }));
        assert!(unfinished.is_err());
        world.transform.insert(scout, far);
        assert!(world.can_see_point(Team::Radiant, far.pos));
    }
}
