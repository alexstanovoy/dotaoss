//! Incremental settlement of the derived stats and their resource caps.

use dotaoss_core::ModifierKind;
use dotaoss_proto::{AbilityId, EffectId, Fixed, HeroId, HeroUpgrades, SlotId, Team, UnitKind};

use crate::engine::SlotBits;

use super::world::settle_summon_stats;
use super::{
    AbilityBook, Entity, Health, Index, Mana, Seat, Stats, StatsCx, Table, Tier, World,
    derive_stats,
};

/// Whether standing barracks armor the towers of `tier`: they do those of the last, by the Ancient.
fn armored_by_barracks(tier: Tier) -> bool {
    usize::from(tier.0) == dotaoss_core::TOWERS.len()
}

#[derive(Clone, Default)]
pub struct DirtyStats {
    pending: SlotBits,
    changed_sources: SlotBits,
    controllers: Vec<Controller>,
    invulnerability_overlays: Vec<Entity>,
    dynamic: SlotBits,
    next_dynamic: SlotBits,
    in_water: SlotBits,
    pub water_changed: bool,
    in_stream: SlotBits,
    has_transform: SlotBits,
    batch: Vec<Entity>,
    #[cfg(any(test, feature = "testing"))]
    last_batch: SlotBits,
    #[cfg(any(test, feature = "testing"))]
    last_population: usize,
    night: Option<bool>,
    wtf: bool,
    destroyed_towers: u16,
    /// The barracks each side has standing, which armor its Tier 4 towers.
    standing_barracks: [u8; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Controller {
    slot: SlotId,
    unit: Entity,
    hero: HeroId,
    upgrades: HeroUpgrades,
    created: bool,
}

impl Controller {
    fn of(seat: &Seat) -> Option<Self> {
        Some(Self {
            slot: seat.slot,
            unit: seat.unit?,
            hero: seat.hero,
            upgrades: seat.upgrades,
            created: seat.created,
        })
    }
}

fn has_oblivion_savant(book: &AbilityBook) -> bool {
    book.slots
        .iter()
        .any(|slot| slot.id == AbilityId::OBLIVION_SAVANT && slot.level > 0)
}

fn health_passive(id: AbilityId) -> bool {
    matches!(
        id,
        AbilityId::BERSERKERS_BLOOD | AbilityId::WISP_EQUILIBRIUM | AbilityId::MAUL
    )
}

/// Whether a passive of `book` goes by the share of a pool its holder has left. A new maximum
/// rebases the pool untracked, so [`derive_stats`] settles these by the pool it leaves.
pub fn reads_pool_share(book: &AbilityBook) -> bool {
    book.slots.iter().any(|slot| {
        slot.level > 0 && (health_passive(slot.id) || slot.id == AbilityId::EQUILIBRIUM)
    })
}

impl DirtyStats {
    /// Remember a protection overlay so the next settlement exposes the base value.
    pub fn note_invulnerability_overlay(&mut self, entity: Entity) {
        self.invulnerability_overlays.push(entity);
    }

    fn record_transform(
        &mut self,
        slot: Index,
        (has_transform, water, stream): (bool, bool, bool),
    ) {
        set_bit(&mut self.has_transform, slot, has_transform);
        set_bit(&mut self.in_water, slot, water);
        set_bit(&mut self.in_stream, slot, stream);
    }
}

fn mark(bits: &mut SlotBits, slot: Index) {
    bits.reserve_slots(slot.0 as usize + 1);
    bits.set(slot, true);
}

fn set_bit(bits: &mut SlotBits, slot: Index, value: bool) {
    if value {
        mark(bits, slot);
    } else if bits.contains(slot) {
        bits.set(slot, false);
    }
}

// These tables have their own cursor. Carrier and spatial indexes can drain their
// changes independently of the stat phase.
#[macro_export]
macro_rules! stat_inputs {
    ($name:ident) => {
        $name!(
            stats,
            def,
            applied,
            team,
            level,
            upgrades,
            stat_bonus,
            modifiers,
            hero,
            owner,
            illusion,
            inventory,
            abilities,
            demo_shared
        )
    };
}

#[cfg(any(test, feature = "testing"))]
thread_local! {
    static WATCH_VIEW_STATS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes every tick this thread runs from now on check that the stats it ends
/// with are the settled ones.
#[cfg(any(test, feature = "testing"))]
pub fn watch_view_stats() {
    WATCH_VIEW_STATS.with(|watch| watch.set(true));
}

impl World {
    pub fn refresh_stats(&mut self) {
        self.sync_shard_abilities();
        for seat in 0..self.seats.len() {
            if let Some(hero) = self.seats[seat].unit {
                self.track_backpack(hero);
            }
        }
        self.settle_all_lost_unholy_strength();
        self.flush_dirty_stats();
        self.guard_structures();
        self.guard_cheated_heroes();
        self.wear_backdoor();
        self.wear_capture_guards();
    }

    /// Settle the stat cache before a consumer needs an in-phase result.
    pub fn ensure_stats(&mut self, entity: Entity) {
        self.ensure_stats_caching_night(entity, &mut None);
    }

    pub fn ensure_stats_caching_night(&mut self, entity: Entity, night: &mut Option<bool>) {
        if !self.def.contains(entity) {
            return;
        }
        let _ = self.settle_lost_unholy_strength(entity);
        if !self.needs_stat_settlement(entity, night) {
            #[cfg(any(test, feature = "testing"))]
            if self.run_test_invariants() {
                self.assert_ensured_stats(entity);
            }
            return;
        }
        self.settle_entity_stats(entity);
        // Settlement can rebase the health of this unit and its Glaives partners.
        // A change in which Dark Ascension carriers are alive can change the night.
        *night = None;
    }

    pub fn needs_stat_settlement(&self, entity: Entity, night: &mut Option<bool>) -> bool {
        let slot = entity.index();
        self.local_stats_changed(slot)
            || self.dirty_stats.dynamic.contains(slot)
            || self.dirty_stats.invulnerability_overlays.contains(&entity)
            || self.dirty_stats.night
                != Some(*night.get_or_insert_with(|| self.time_of_day().night))
            || self.dirty_stats.wtf != self.wtf
            || self.pool_inputs_changed(entity)
            || self.stats.get(entity).is_none()
            || self.linked_stat_inputs_changed(entity, &self.dirty_stats)
            || self.dynamic_stat_carriers().any(|unit| unit == entity)
            || self.abilities.get(entity).is_some_and(reads_pool_share)
            || (self.dirty_stats.destroyed_towers != self.pugna.destroyed_towers
                && self.abilities.get(entity).is_some_and(has_oblivion_savant))
            || (self
                .tier
                .get(entity)
                .copied()
                .is_some_and(armored_by_barracks)
                && self.dirty_stats.standing_barracks != self.standing_barracks())
            || self.transform_inputs_changed(entity, &self.dirty_stats)
    }

    fn transform_inputs_changed(&self, entity: Entity, dirty: &DirtyStats) -> bool {
        let slot = entity.index();
        if !dirty.water_changed && !self.transform.stat_changed(slot) {
            return false;
        }
        let (has_transform, water, stream) = self.transform_stat_inputs(entity);
        has_transform != dirty.has_transform.contains(slot)
            || water != dirty.in_water.contains(slot)
            || stream
            || dirty.in_stream.contains(slot)
    }

    fn transform_stat_inputs(&self, entity: Entity) -> (bool, bool, bool) {
        let pos = self.pos(entity);
        let water = pos.is_some_and(|at| self.in_water(at));
        (
            pos.is_some(),
            water,
            pos.is_some_and(|at| self.stream_flow(at).is_some()),
        )
    }

    pub fn settle_entity_stats(&mut self, entity: Entity) {
        let was_immune = self
            .stats
            .get(entity)
            .is_some_and(|stats| stats.spell_immune);
        let inputs = self.transform_stat_inputs(entity);
        self.dirty_stats.record_transform(entity.index(), inputs);
        self.clear_stat_inputs(entity);
        self.derive_stat_batch(Some(&[entity]), false);
        if was_immune
            != self
                .stats
                .get(entity)
                .is_some_and(|stats| stats.spell_immune)
        {
            self.settle_glaives_partners(entity);
        }
    }

    fn settle_glaives_partners(&mut self, entity: Entity) {
        let mut partners: Vec<_> = self
            .modifiers
            .get(entity)
            .into_iter()
            .flat_map(|mods| mods.active())
            .filter_map(|held| match held.kind {
                ModifierKind::GlaivesTransfer {
                    partner, amount, ..
                } if amount < 0 => self.of_wire(partner),
                _ => None,
            })
            .collect();
        partners.sort_unstable();
        partners.dedup();
        for partner in partners {
            self.clear_stat_inputs(partner);
            self.derive_stat_batch(Some(&[partner]), false);
        }
    }

    pub fn flush_dirty_stats(&mut self) {
        let mut dirty = std::mem::take(&mut self.dirty_stats);
        for entity in dirty.invulnerability_overlays.drain(..) {
            if let Some(stats) = self.stats.get_mut_untracked(entity) {
                stats.invulnerable = false;
            }
        }
        self.collect_stat_changes(&mut dirty);
        let dirty_inner = &mut *dirty;
        dirty_inner.batch.extend(
            dirty_inner
                .pending
                .ones()
                .filter_map(|slot| self.entities.at_slot(slot))
                .filter(|&entity| self.def.contains(entity)),
        );
        #[cfg(any(test, feature = "testing"))]
        let verify = self.run_test_invariants() || verify_dirty_stats();
        #[cfg(not(any(test, feature = "testing")))]
        let verify = verify_dirty_stats();
        self.derive_stat_batch(Some(&dirty_inner.batch), verify);
        for i in 0..dirty_inner.batch.len() {
            let entity = dirty_inner.batch[i];
            dirty_inner.record_transform(entity.index(), self.transform_stat_inputs(entity));
        }
        #[cfg(any(test, feature = "testing"))]
        if self.run_test_invariants() {
            dirty_inner.last_batch.clear();
            dirty_inner.last_population = self
                .entities
                .iter()
                .filter(|&unit| self.def.contains(unit))
                .count();
            for entity in &dirty_inner.batch {
                mark(&mut dirty_inner.last_batch, entity.index());
            }
        }
        dirty_inner.batch.clear();
        dirty_inner.pending.clear();
        dirty_inner.changed_sources.clear();
        dirty_inner.controllers.clear();
        dirty_inner
            .controllers
            .extend(self.seats.iter().filter_map(Controller::of));
        self.dirty_stats = dirty;
        self.clear_all_stat_inputs();
    }

    fn local_stats_changed(&self, slot: Index) -> bool {
        macro_rules! changed {
            ($($field:ident),+) => { $(self.$field.stat_changed(slot))||+ };
        }
        stat_inputs!(changed)
    }

    fn clear_stat_inputs(&mut self, entity: Entity) {
        self.dirty_stats
            .invulnerability_overlays
            .retain(|&guarded| guarded != entity);
        let slot = entity.index();
        if self.local_stats_changed(slot) {
            mark(&mut self.dirty_stats.changed_sources, slot);
        }
        macro_rules! clear {
            ($($field:ident),+) => { $(self.$field.clear_stat_change(slot);)+ };
        }
        stat_inputs!(clear);
        self.health.clear_stat_change(slot);
        self.mana.clear_stat_change(slot);
        self.transform.clear_stat_change(slot);
    }

    fn clear_all_stat_inputs(&mut self) {
        macro_rules! clear {
            ($($field:ident),+) => { $(self.$field.clear_stat_changes();)+ };
        }
        stat_inputs!(clear);
        self.health.clear_stat_changes();
        self.mana.clear_stat_changes();
        self.transform.clear_stat_changes();
    }

    fn collect_stat_changes(&self, dirty: &mut DirtyStats) {
        macro_rules! collect {
            ($($field:ident),+) => {
                $(for slot in self.$field.stat_changed_slots() { mark(&mut dirty.pending, slot); })+
            };
        }
        stat_inputs!(collect);
        let night = self.time_of_day().night;
        if dirty.night.replace(night) != Some(night) || dirty.wtf != self.wtf {
            dirty.wtf = self.wtf;
            for entity in self.entities.iter() {
                mark(&mut dirty.pending, entity.index());
            }
        }
        for slot in self
            .health
            .stat_changed_slots()
            .chain(self.mana.stat_changed_slots())
        {
            if let Some(entity) = self.entities.at_slot(slot)
                && self.pool_inputs_changed(entity)
            {
                mark(&mut dirty.pending, slot);
            }
        }
        let moved = self
            .transform
            .stat_changed_slots()
            .filter_map(|slot| self.entities.at_slot(slot));
        let water_candidates = dirty
            .water_changed
            .then(|| self.entities.iter())
            .into_iter()
            .flatten();
        for entity in moved.chain(water_candidates) {
            if self.transform_inputs_changed(entity, dirty) {
                mark(&mut dirty.pending, entity.index());
            }
        }
        dirty.water_changed = false;
        self.collect_global_stat_changes(dirty);
        self.collect_dynamic_stat_carriers(dirty);
        self.collect_linked_stat_changes(dirty);
    }

    fn collect_global_stat_changes(&self, dirty: &mut DirtyStats) {
        // Tower losses change Oblivion Savant without writing the wearer's components.
        if dirty.destroyed_towers != self.pugna.destroyed_towers {
            dirty.destroyed_towers = self.pugna.destroyed_towers;
            for (entity, book) in self.abilities.iter() {
                if has_oblivion_savant(book) {
                    mark(&mut dirty.pending, entity.index());
                }
            }
        }
        let standing = self.standing_barracks();
        if std::mem::replace(&mut dirty.standing_barracks, standing) != standing {
            for (entity, _) in self
                .tier
                .iter()
                .filter(|&(_, tier)| armored_by_barracks(*tier))
            {
                mark(&mut dirty.pending, entity.index());
            }
        }
    }

    fn standing_barracks(&self) -> [u8; 2] {
        [Team::Radiant, Team::Dire].map(|side| {
            let standing = self.rax.iter().filter(|&(barracks, _)| {
                self.team.get(barracks) == Some(&side)
                    && self
                        .health
                        .get(barracks)
                        .is_some_and(|pool| pool.hp > Fixed::ZERO)
            });
            standing.count().try_into().unwrap_or(u8::MAX)
        })
    }

    fn pool_inputs_changed(&self, entity: Entity) -> bool {
        let slot = entity.index();
        let health_changed = self.health.stat_changed(slot);
        let mana_changed = self.mana.stat_changed(slot);
        if !health_changed && !mana_changed {
            return false;
        }
        if self.has_pool_dependent_stats(entity, health_changed, mana_changed) {
            return true;
        }
        let Some(stats) = self.stats.get(entity) else {
            return false;
        };
        debug_assert!(
            stats.overflow_mana <= stats.temp_mana_room.unwrap_or(Fixed::ZERO),
            "an overflow past the room made for it would change with the mana held"
        );
        // Even a stat-neutral pool write can require a clamp.
        self.health
            .get(entity)
            .is_some_and(|pool| !(Fixed::ZERO..=stats.max_hp).contains(&pool.hp))
            || self
                .mana
                .get(entity)
                .is_some_and(|pool| !(Fixed::ZERO..=stats.max_mana).contains(&pool.mana))
    }

    fn has_pool_dependent_stats(&self, entity: Entity, health: bool, mana: bool) -> bool {
        // Missing-health regeneration comes from carried items. The other reads are
        // keyed to ability IDs so drafted units get the same invalidation as native kits.
        (health
            && (self.inventory.contains(entity)
                || self.has_effect(entity, EffectId::WITHERING_MIST)))
            || self.abilities.get(entity).is_some_and(|book| {
                book.slots.iter().any(|slot| {
                    (health && health_passive(slot.id))
                        || (mana
                            && matches!(
                                slot.id,
                                AbilityId::EQUILIBRIUM | AbilityId::CHILLING_TOUCH
                            ))
                })
            })
    }

    fn collect_dynamic_stat_carriers(&self, dirty: &mut DirtyStats) {
        let active = &mut dirty.next_dynamic;
        for (entity, march) in self.march.iter() {
            if march.off_lane_ticks > 0 {
                mark(active, entity.index());
            }
        }
        for entity in self.dynamic_stat_carriers() {
            mark(active, entity.index());
        }
        for (entity, book) in self.abilities.iter() {
            if reads_pool_share(book) {
                mark(active, entity.index());
            }
        }
        for (entity, bag) in self.inventory.iter() {
            if bag.neutral.is_some_and(|slot| {
                slot.artifact.id == super::systems::item_runtime::neutral::HARMONIZER
            }) {
                mark(active, entity.index());
            }
        }
        for (entity, row) in self.modifiers.iter() {
            if row
                .active()
                .any(|held| held.kind.effect_id() == EffectId::BREAK_OF_DAWN)
            {
                mark(active, entity.index());
            }
        }
        // A departing carrier still needs one pass to remove its old contribution.
        for slot in dirty.dynamic.ones().chain(active.ones()) {
            mark(&mut dirty.pending, slot);
        }
        std::mem::swap(&mut dirty.dynamic, active);
        active.clear();
    }

    fn dynamic_stat_carriers(&self) -> impl Iterator<Item = Entity> + '_ {
        self.timed_summons
            .0
            .iter()
            .flat_map(|summon| [summon.entity, summon.owner])
            .chain(self.demo_hidden.iter().map(|(unit, _)| unit))
            .chain(self.wisp.tethers.iter().map(|link| link.caster))
            .chain(self.viper.corrosive_boosts.iter().map(|boost| boost.viper))
            .chain(self.weaver.threads.iter().map(|link| link.caster))
            .chain(self.clinkz.death_pact_hp.iter().map(|entry| entry.unit))
            .chain(self.rattletrap.cog_rings.iter().map(|ring| ring.owner))
            .chain(self.meepo.geomancy.iter().map(|entry| entry.unit))
            .chain(
                self.obsidian_destroyer
                    .mana_steals
                    .iter()
                    .map(|steal| steal.wearer),
            )
            .chain(self.death_prophet.charges.iter().map(|charge| charge.owner))
            .chain(self.neutral_items_rt.broken_regalia.iter().copied())
            .chain(self.lone_druid.forms.iter().map(|form| form.druid))
            .chain(self.bex.horrors.iter().map(|horror| horror.unit))
            .chain(self.brewmaster.splits.iter().map(|split| split.hero))
            .chain(
                self.grimstroke
                    .soulbinds
                    .iter()
                    .flat_map(|pair| [Some(pair.primary), pair.secondary].into_iter().flatten()),
            )
            .chain(self.invoker.choices.iter().map(|choice| choice.owner))
            .chain(
                self.lairs
                    .iter()
                    .filter_map(|lair| lair.journey.and(lair.unit)),
            )
    }

    fn collect_linked_stat_changes(&self, dirty: &mut DirtyStats) {
        for (entity, _) in self.def.iter() {
            if !dirty.pending.contains(entity.index())
                && self.entities.contains(entity)
                && self.linked_stat_inputs_changed(entity, dirty)
            {
                mark(&mut dirty.pending, entity.index());
            }
        }
    }

    fn linked_stat_inputs_changed(&self, entity: Entity, dirty: &DirtyStats) -> bool {
        self.controller_stat_input_changed(entity, dirty)
            // A cross-owner illusion still reads its template's talent.
            || self
                .illusion
                .get(entity)
                .is_some_and(|illusion| self.source_stats_changed(illusion.of, dirty))
            || self.modifiers.get(entity).is_some_and(|row| {
                row.active()
                    .any(|held| self.stat_dependency_changed(held, dirty))
            })
    }

    fn controller_stat_input_changed(&self, entity: Entity, dirty: &DirtyStats) -> bool {
        let Some(&slot) = self.owner.get(entity) else {
            return false;
        };
        if !self.def.get(entity).is_some_and(|def| {
            def.0.kind == UnitKind::Hero || dotaoss_core::kind_def(def.0.kind).creep
        }) {
            return false;
        }
        let current = self.seat(slot).and_then(Controller::of);
        let previous = dirty
            .controllers
            .iter()
            .find(|controller| controller.slot == slot)
            .copied();
        if current != previous {
            return true;
        }
        current
            .is_some_and(|held| held.unit != entity && self.source_stats_changed(held.unit, dirty))
    }

    fn source_stats_changed(&self, entity: Entity, dirty: &DirtyStats) -> bool {
        self.local_stats_changed(entity.index())
            || dirty.changed_sources.contains(entity.index())
            || !self.entities.contains(entity)
    }

    fn stat_dependency_changed(&self, held: &super::Modifier, dirty: &DirtyStats) -> bool {
        if let ModifierKind::GlaivesTransfer { partner, .. } = held.kind {
            return self
                .of_wire(partner)
                .is_none_or(|unit| self.source_stats_changed(unit, dirty));
        }
        let reads_source = held.is_breakable()
            || matches!(held.kind, ModifierKind::BoneGuardSummon { .. })
            || matches!(
                held.kind.effect_id(),
                EffectId::MARCI_BODYGUARDED
                    | EffectId::STICKY_NAPALM
                    | EffectId::CORROSIVE_WEAPONRY
                    | EffectId::LYCAN_WOLF
                    | EffectId::INK_TRAIL_DEBUFF
                    | EffectId::BEX_COSMIC_HORROR_BEHAVIOR
            )
            || dotaoss_core::item_modifier(held.kind)
                .is_some_and(|template| template.restoration.is_some());
        reads_source
            && held
                .source
                .is_some_and(|source| self.source_stats_changed(source, dirty))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn stats_were_flushed(&self, entity: Entity) -> bool {
        self.dirty_stats.last_batch.contains(entity.index())
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn stats_flush_counts(&self) -> (usize, usize) {
        (
            self.dirty_stats.last_batch.len(),
            self.dirty_stats.last_population,
        )
    }

    #[cfg(any(test, feature = "testing"))]
    fn assert_ensured_stats(&mut self, entity: Entity) {
        let only = [entity];
        let cx = self.stat_context(Some(&only));
        let mut expected = recompute(&cx, cx.only);
        settle_summon_stats(&self.timed_summons, Some(&only), &mut expected.stats);
        self.specialist
            .settle_substitution_stats(Some(&only), &mut expected.stats);
        let overlays = self.stat_overlays(Some(&only));
        super::stat_overlays::settle_stat_overlays(&overlays, &mut expected.stats);
        super::match_tether_speeds(&self.wisp.tethers, &mut expected.stats);
        self.assert_entity_stats_equal(entity, &expected);
    }

    /// Units whose cached stats differ from stats derived afresh from the
    /// state they now stand in, as `(unit, cached, fresh)`. What the view
    /// shows is the cached table, so any entry is a stat the view shows
    /// before the change that moved it has settled. Structures are skipped:
    /// their guards are laid over the derived stats on purpose, and so is any
    /// unit's invulnerability a guard holds.
    #[cfg(any(test, feature = "testing"))]
    pub fn unsettled_stats(&mut self) -> Vec<(Entity, Stats, Stats)> {
        let mut unsettled = Vec::new();
        let entities: Vec<Entity> = self.entities.iter().collect();
        for entity in entities {
            let is_structure = self
                .kind
                .get(entity)
                .is_some_and(|&kind| dotaoss_core::kind_def(kind).structure);
            if !self.def.contains(entity) || is_structure {
                continue;
            }
            let only = [entity];
            let cx = self.stat_context(Some(&only));
            let mut expected = recompute(&cx, cx.only);
            settle_summon_stats(&self.timed_summons, Some(&only), &mut expected.stats);
            self.specialist
                .settle_substitution_stats(Some(&only), &mut expected.stats);
            let overlays = self.stat_overlays(Some(&only));
            super::stat_overlays::settle_stat_overlays(&overlays, &mut expected.stats);
            super::match_tether_speeds(&self.wisp.tethers, &mut expected.stats);
            if let (Some(cached), Some(fresh)) =
                (self.stats.get(entity), expected.stats.get(entity))
            {
                // A guard (a cheat's, a Guarded unit's) lays invulnerability over the derived stats.
                let mut fresh = *fresh;
                fresh.invulnerable |= cached.invulnerable;
                if *cached != fresh {
                    unsettled.push((entity, *cached, fresh));
                }
            }
        }
        unsettled
    }

    /// Panics when a unit's stats stand unsettled at the end of a tick, for
    /// worlds whose test asked to be watched (`watch_view_stats`).
    #[cfg(any(test, feature = "testing"))]
    pub fn assert_view_stats_settled(&mut self) {
        static SWEEP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let sweep = *SWEEP.get_or_init(|| std::env::var_os("DOTAOSS_WATCH_VIEW_STATS").is_some());
        if !sweep && !WATCH_VIEW_STATS.with(std::cell::Cell::get) {
            return;
        }
        if let Some((entity, cached, fresh)) = self.unsettled_stats().into_iter().next() {
            panic!(
                "tick {}: the view would show unsettled stats of {entity:?} (kind {:?}, hero {:?}, modifiers {:?}): cached {cached:?}, fresh {fresh:?}",
                self.tick,
                self.kind.get(entity),
                self.hero.get(entity),
                self.modifiers.get(entity),
            );
        }
    }

    fn stat_context<'a>(&'a mut self, only: Option<&'a [Entity]>) -> StatsCx<'a> {
        self.sync_active_heroes();
        let night = self.time_of_day().night;
        let natural = dotaoss_core::time_of_day(self.day_clock(), self.schedule());
        let natural_day_share =
            (!natural.night).then_some((natural.ticks_left, dotaoss_core::rules::HALF_DAY_TICKS));
        StatsCx {
            lairs: &self.lairs,
            seats: &self.seats,
            hero_body_role: &self.hero_body_role,
            active_heroes: self.active_heroes,
            entities: &self.entities,
            def: &self.def,
            level: &self.level,
            upgrades: &self.upgrades,
            bonus: &self.stat_bonus,
            inventory: &self.inventory,
            inventory_role: &self.inventory_role,
            owner: &self.owner,
            team: &self.team,
            modifiers: &self.modifiers,
            applied: &self.applied,
            abilities: &self.abilities,
            illusion: &self.illusion,
            viper: &self.viper,
            ability_charges: &self.death_prophet.charges,
            timed_summons: &self.timed_summons,
            od_mana_steals: &self.obsidian_destroyer.mana_steals,
            weaver: &self.weaver,
            clinkz: &self.clinkz,
            morph_forms: &self.morphling.forms,
            rattletrap: &self.rattletrap,
            meepo: &self.meepo,
            grimstroke: &self.grimstroke,
            invoker_choices: &self.invoker.choices,
            transform: &self.transform,
            ground: &self.ground,
            water_tick: self.tick,
            ground_zones: &self.owned_effects.records.ground_zones,
            water_streams: self.map.water_streams,
            stats: &mut self.stats,
            health: &mut self.health,
            mana: &mut self.mana,
            night,
            natural_day_share,
            solar_days: &self.dawnbreaker.solar_days,
            pending_splits: &self.brewmaster.splits,
            neutral_items: &self.neutral_items_rt,
            march: &self.march,
            destroyed_towers: self.pugna.destroyed_towers,
            only,
            wtf: self.wtf,
        }
    }

    fn derive_stat_batch(&mut self, only: Option<&[Entity]>, verify: bool) {
        let cx = self.stat_context(only);
        let expected = verify.then(|| recompute(&cx, None));
        derive_stats(cx);
        settle_summon_stats(&self.timed_summons, only, &mut self.stats);
        self.specialist
            .settle_substitution_stats(only, &mut self.stats);
        let overlays = self.stat_overlays(only);
        super::stat_overlays::settle_stat_overlays(&overlays, &mut self.stats);
        super::match_tether_speeds(&self.wisp.tethers, &mut self.stats);
        if let Some(mut expected) = expected {
            settle_summon_stats(&self.timed_summons, None, &mut expected.stats);
            self.specialist
                .settle_substitution_stats(None, &mut expected.stats);
            let overlays = self.stat_overlays(None);
            super::stat_overlays::settle_stat_overlays(&overlays, &mut expected.stats);
            super::match_tether_speeds(&self.wisp.tethers, &mut expected.stats);
            self.assert_stats_equal(&expected);
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn assert_dirty_complete(&self) {
        let mut full = self.clone();
        full.derive_stat_batch(None, false);
        full.guard_structures();
        full.guard_cheated_heroes();
        self.assert_stats_equal(&StatsReplay {
            stats: full.stats,
            health: full.health,
            mana: full.mana,
        });
    }

    fn assert_stats_equal(&self, expected: &StatsReplay) {
        for entity in self.entities.iter() {
            self.assert_entity_stats_equal(entity, expected);
        }
    }

    fn assert_entity_stats_equal(&self, entity: Entity, expected: &StatsReplay) {
        assert_eq!(
            self.stats.get(entity),
            expected.stats.get(entity),
            "dirty stats differ at tick {} for {entity:?}, kind {:?}, hero {:?}, modifiers {:?}",
            self.tick,
            self.kind.get(entity),
            self.hero.get(entity),
            self.modifiers.get(entity)
        );
        assert_eq!(
            self.health.get(entity),
            expected.health.get(entity),
            "dirty health at tick {} for {entity:?}",
            self.tick
        );
        assert_eq!(
            self.mana.get(entity),
            expected.mana.get(entity),
            "dirty mana at tick {} for {entity:?}",
            self.tick
        );
    }
}

struct StatsReplay {
    stats: Table<Stats>,
    health: Table<Health>,
    mana: Table<Mana>,
}

fn recompute(cx: &StatsCx<'_>, only: Option<&[Entity]>) -> StatsReplay {
    let mut result = StatsReplay {
        stats: cx.stats.clone(),
        health: cx.health.clone(),
        mana: cx.mana.clone(),
    };
    derive_stats(StatsCx {
        stats: &mut result.stats,
        health: &mut result.health,
        mana: &mut result.mana,
        only,
        ..*cx
    });
    result
}

fn verify_dirty_stats() -> bool {
    cfg!(test)
        || *std::sync::OnceLock::get_or_init(&VERIFY, || {
            std::env::var_os("DOTAOSS_VERIFY_DIRTY_STATS").is_some_and(|value| value == "1")
        })
}

static VERIFY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
