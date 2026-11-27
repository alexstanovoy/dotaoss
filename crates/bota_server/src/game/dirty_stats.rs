//! Incremental settlement of the derived stats and their resource caps.

use bota_core::ModifierKind;
use bota_proto::{AbilityId, EffectId, Fixed, HeroId, HeroUpgrades, SlotId, UnitKind};

use crate::engine::SlotBits;

use super::world::settle_summon_stats;
use super::{
    AbilityBook, Entity, Health, Index, Mana, Seat, Stats, StatsCx, Table, World, derive_stats,
};

#[derive(Clone, Default)]
pub(super) struct DirtyStats {
    pending: SlotBits,
    changed_sources: SlotBits,
    controllers: Vec<Controller>,
    invulnerability_overlays: Vec<Entity>,
    dynamic: SlotBits,
    next_dynamic: SlotBits,
    batch: Vec<Entity>,
    #[cfg(test)]
    last_batch: SlotBits,
    #[cfg(test)]
    last_population: usize,
    out_of_lane: Vec<Entity>,
    night: Option<bool>,
    wtf: bool,
    destroyed_towers: u16,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Controller {
    slot: SlotId,
    unit: Entity,
    hero: HeroId,
    upgrades: HeroUpgrades,
}

impl Controller {
    fn of(seat: &Seat) -> Option<Self> {
        Some(Self {
            slot: seat.slot,
            unit: seat.unit?,
            hero: seat.hero,
            upgrades: seat.upgrades,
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

// These passives read the pool before derivation rebases it. A rebase can
// change the next result even after the pool's tracked writes were consumed.
fn has_pre_rebase_pool_passive(book: &AbilityBook) -> bool {
    book.slots.iter().any(|slot| {
        slot.level > 0 && (health_passive(slot.id) || slot.id == AbilityId::EQUILIBRIUM)
    })
}

impl DirtyStats {
    /// Remember a protection overlay so the next settlement exposes the base value.
    pub(super) fn note_invulnerability_overlay(&mut self, entity: Entity) {
        self.invulnerability_overlays.push(entity);
    }
}

fn mark(bits: &mut SlotBits, slot: Index) {
    bits.reserve_slots(slot.0 as usize + 1);
    bits.set(slot, true);
}

// These tables have their own cursor. Carrier and spatial indexes can drain their
// changes independently of the stat phase.
macro_rules! stat_inputs {
    ($name:ident) => {
        $name!(
            stats, def, applied, team, level, upgrades, stat_bonus, modifiers, hero, owner,
            illusion, inventory, abilities
        )
    };
}

impl World {
    pub(crate) fn refresh_stats(&mut self) {
        self.sync_shard_abilities();
        for seat in 0..self.seats.len() {
            if let Some(hero) = self.seats[seat].unit {
                self.track_backpack(hero);
            }
        }
        self.flush_dirty_stats();
        self.guard_structures();
        self.guard_cheated_heroes();
        self.wear_backdoor();
        self.wear_capture_guards();
    }

    /// Settle the stat cache before a consumer needs an in-phase result.
    pub(crate) fn ensure_stats(&mut self, entity: Entity) {
        self.ensure_stats_caching_night(entity, &mut None);
    }

    pub(super) fn ensure_stats_caching_night(&mut self, entity: Entity, night: &mut Option<bool>) {
        if !self.def.contains(entity) {
            return;
        }
        if !self.needs_stat_settlement(entity, night) {
            #[cfg(test)]
            self.assert_ensured_stats(entity);
            return;
        }
        self.settle_entity_stats(entity);
        // Settlement can rebase the health of this unit and its Glaives partners.
        // A change in which Dark Ascension carriers are alive can change the night.
        *night = None;
    }

    pub(super) fn needs_stat_settlement(&self, entity: Entity, night: &mut Option<bool>) -> bool {
        let slot = entity.index();
        self.local_stats_changed(slot)
            || self.dirty_stats.dynamic.contains(slot)
            || self.dirty_stats.invulnerability_overlays.contains(&entity)
            || self.dirty_stats.night
                != Some(*night.get_or_insert_with(|| self.time_of_day().night))
            || self.dirty_stats.wtf != self.wtf
            || self.modifiers.contains(entity) && self.is_lane_creep_out_of_lane(entity)
            || self.pool_inputs_changed(entity)
            || self.stats.get(entity).is_none()
            || self.linked_stat_inputs_changed(entity, &self.dirty_stats)
            || self.dynamic_stat_carriers().any(|unit| unit == entity)
            || self
                .abilities
                .get(entity)
                .is_some_and(has_pre_rebase_pool_passive)
            || (self.dirty_stats.destroyed_towers != self.pugna.destroyed_towers
                && self.abilities.get(entity).is_some_and(has_oblivion_savant))
    }

    pub(super) fn settle_entity_stats(&mut self, entity: Entity) {
        let outside = self.is_lane_creep_out_of_lane(entity).then_some(entity);
        let was_immune = self
            .stats
            .get(entity)
            .is_some_and(|stats| stats.spell_immune);
        self.clear_stat_inputs(entity);
        self.derive_stat_batch(Some(&[entity]), outside.as_slice(), false);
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
            let outside = self.is_lane_creep_out_of_lane(partner).then_some(partner);
            self.clear_stat_inputs(partner);
            self.derive_stat_batch(Some(&[partner]), outside.as_slice(), false);
        }
    }

    pub(crate) fn flush_dirty_stats(&mut self) {
        let mut dirty = std::mem::take(&mut self.dirty_stats);
        for entity in dirty.invulnerability_overlays.drain(..) {
            if let Some(stats) = self.stats.get_mut_untracked(entity) {
                stats.invulnerable = false;
            }
        }
        self.collect_stat_changes(&mut dirty);
        dirty.batch.extend(
            dirty
                .pending
                .ones()
                .filter_map(|slot| self.entities.at_slot(slot))
                .filter(|&entity| self.def.contains(entity)),
        );
        self.derive_stat_batch(Some(&dirty.batch), &dirty.out_of_lane, verify_dirty_stats());
        #[cfg(test)]
        {
            dirty.last_batch.clear();
            dirty.last_population = self
                .entities
                .iter()
                .filter(|&unit| self.def.contains(unit))
                .count();
            for entity in &dirty.batch {
                mark(&mut dirty.last_batch, entity.index());
            }
        }
        dirty.batch.clear();
        dirty.pending.clear();
        dirty.changed_sources.clear();
        dirty.out_of_lane.clear();
        dirty.controllers.clear();
        dirty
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
    }

    fn clear_all_stat_inputs(&mut self) {
        macro_rules! clear {
            ($($field:ident),+) => { $(self.$field.clear_stat_changes();)+ };
        }
        stat_inputs!(clear);
        self.health.clear_stat_changes();
        self.mana.clear_stat_changes();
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
        // Even a stat-neutral pool write can require a clamp.
        let Some(stats) = self.stats.get(entity) else {
            return false;
        };
        self.health
            .get(entity)
            .is_some_and(|pool| !(Fixed::ZERO..=stats.max_hp).contains(&pool.hp))
            || self.mana.get(entity).is_some_and(|pool| {
                let cap = stats.max_mana + Fixed::from_int(stats.temp_mana);
                !(Fixed::ZERO..=cap).contains(&pool.mana)
            })
    }

    fn has_pool_dependent_stats(&self, entity: Entity, health: bool, mana: bool) -> bool {
        // Missing-health regeneration comes from carried items. The other reads are
        // keyed to ability IDs so drafted units get the same invalidation as native kits.
        (health && self.inventory.contains(entity))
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
        for (entity, _) in self.march.iter() {
            if self.is_lane_creep_out_of_lane(entity) {
                mark(active, entity.index());
                dirty.out_of_lane.push(entity);
            }
        }
        for entity in self.dynamic_stat_carriers() {
            mark(active, entity.index());
        }
        for (entity, book) in self.abilities.iter() {
            if has_pre_rebase_pool_passive(book) {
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
            .chain(self.wisp.tethers.iter().map(|link| link.caster))
            .chain(self.viper.corrosive_boosts.iter().map(|boost| boost.viper))
            .chain(self.weaver.threads.iter().map(|link| link.caster))
            .chain(self.clinkz.death_pact_hp.iter().map(|entry| entry.unit))
            .chain(self.rattletrap.cog_rings.iter().map(|ring| ring.owner))
            .chain(
                self.obsidian_destroyer
                    .mana_steals
                    .iter()
                    .flat_map(|steal| [steal.caster, steal.victim]),
            )
            .chain(self.death_prophet.charges.iter().map(|charge| charge.owner))
            .chain(self.neutral_items_rt.broken_regalia.iter().copied())
            .chain(self.lone_druid.forms.iter().map(|form| form.druid))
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
            def.0.kind == UnitKind::Hero || bota_core::kind_def(def.0.kind).creep
        }) {
            return false;
        }
        let current = self.seat(slot).and_then(Controller::of);
        let previous = dirty
            .controllers
            .iter()
            .find(|controller| controller.slot == slot)
            .copied();
        if current != previous
            && current
                .into_iter()
                .chain(previous)
                .any(|held| held.unit == entity)
        {
            return true;
        }
        let current = current.map(|held| held.unit);
        current != previous.map(|held| held.unit)
            || current.is_some_and(|unit| unit != entity && self.source_stats_changed(unit, dirty))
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
        let reads_source = held.breakable
            || matches!(held.kind, ModifierKind::BoneGuardSummon { .. })
            || matches!(
                held.kind.effect_id(),
                EffectId::MARCI_BODYGUARDED
                    | EffectId::STICKY_NAPALM
                    | EffectId::CORROSIVE_WEAPONRY
                    | EffectId::LYCAN_WOLF
                    | EffectId::INK_TRAIL_DEBUFF
            )
            || bota_core::item_modifier(held.kind)
                .is_some_and(|template| template.restoration.is_some());
        reads_source
            && held
                .source
                .is_some_and(|source| self.source_stats_changed(source, dirty))
    }

    #[cfg(test)]
    pub(crate) fn stats_were_flushed(&self, entity: Entity) -> bool {
        self.dirty_stats.last_batch.contains(entity.index())
    }

    #[cfg(test)]
    pub(crate) fn stats_flush_counts(&self) -> (usize, usize) {
        (
            self.dirty_stats.last_batch.len(),
            self.dirty_stats.last_population,
        )
    }

    #[cfg(test)]
    fn assert_ensured_stats(&mut self, entity: Entity) {
        let outside = self.is_lane_creep_out_of_lane(entity).then_some(entity);
        let only = [entity];
        let cx = self.stat_context(Some(&only), outside.as_slice());
        let mut expected = recompute(&cx, cx.only);
        settle_summon_stats(&self.timed_summons, Some(&only), &mut expected.stats);
        self.specialist
            .settle_substitution_stats(Some(&only), &mut expected.stats);
        let overlays = self.stat_overlays(Some(&only));
        super::stat_overlays::settle_stat_overlays(&overlays, &mut expected.stats);
        super::match_tether_speeds(&self.wisp.tethers, &mut expected.stats);
        self.assert_entity_stats_equal(entity, &expected);
    }

    fn stat_context<'a>(
        &'a mut self,
        only: Option<&'a [Entity]>,
        outside: &'a [Entity],
    ) -> StatsCx<'a> {
        let night = self.time_of_day().night;
        StatsCx {
            lairs: &self.lairs,
            seats: &self.seats,
            hero_body_role: &self.hero_body_role,
            entities: &self.entities,
            def: &self.def,
            level: &self.level,
            upgrades: &self.upgrades,
            bonus: &self.stat_bonus,
            inventory: &self.inventory,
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
            rattletrap: &self.rattletrap,
            transform: &self.transform,
            stats: &mut self.stats,
            health: &mut self.health,
            mana: &mut self.mana,
            night,
            broken_regalia: &self.neutral_items_rt.broken_regalia,
            out_of_lane_creeps: outside,
            destroyed_towers: self.pugna.destroyed_towers,
            only,
            wtf: self.wtf,
        }
    }

    fn derive_stat_batch(&mut self, only: Option<&[Entity]>, outside: &[Entity], verify: bool) {
        let cx = self.stat_context(only, outside);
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

    #[cfg(test)]
    pub(crate) fn assert_dirty_complete(&self) {
        let mut full = self.clone();
        let outside: Vec<_> = self
            .entities
            .iter()
            .filter(|&entity| self.is_lane_creep_out_of_lane(entity))
            .collect();
        full.derive_stat_batch(None, &outside, false);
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
            std::env::var_os("BOTA_VERIFY_DIRTY_STATS").is_some_and(|value| value == "1")
        })
}

static VERIFY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
