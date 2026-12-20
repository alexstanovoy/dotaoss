//! Derived membership of allocated entities in runtime ability and effect systems.

use dotaoss_core::{KitMask, ability_kit_mask};
use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::engine::{INITIAL_SLOT_CAPACITY, Index, SlotBits, Table};
use crate::game::{Entity, World};

/// Kits capable of acquiring arbitrary foreign hero abilities or modifiers at runtime.
const FOREIGN_KIT_MASK: KitMask = KitMask::of_all(&[
    &dotaoss_core::heroes::rubick::HERO,
    &dotaoss_core::heroes::morphling::HERO,
]);

/// 128-bit active-kit presence bitset (`[u64; 2]`) maintained on [`World`].
///
/// Tracks every hero kit present in the match (via `World::hero`, `World::seats`, and carried
/// abilities) so hero step dispatchers, teardown paths, and passive stat derivation skip the
/// ~118 absent kits in O(1). Falls back conservatively (`foreign_kits = true`) when Rubick,
/// Morphling, Ability Draft, or synthetic hero-less worlds are active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeroBitset {
    bits: KitMask,
    foreign_kits: bool,
    seats_len: usize,
    drafted: bool,
    initialized: bool,
}

impl HeroBitset {
    #[inline]
    pub fn invalidate(&mut self) {
        self.initialized = false;
    }

    #[inline]
    pub fn record_hero(&mut self, hero: HeroId) {
        let mask = KitMask::of_hero_id(hero);
        self.bits.insert(mask);
        if mask.intersects(FOREIGN_KIT_MASK) {
            self.foreign_kits = true;
        }
    }

    #[inline]
    pub fn record_mask(&mut self, mask: KitMask) {
        self.bits.insert(mask);
        if mask.intersects(FOREIGN_KIT_MASK) {
            self.foreign_kits = true;
        }
    }

    /// True if any kit in `mask` is present in the match or cross-hero kits may be active.
    #[inline]
    pub const fn may_have(self, mask: KitMask) -> bool {
        !self.initialized || self.foreign_kits || self.bits.intersects(mask)
    }

    /// Raw `[u64; 2]` presence bits (ignoring `foreign_kits`).
    #[cfg(test)]
    #[inline]
    pub const fn raw_bits(self) -> [u64; 2] {
        self.bits.0
    }
}

#[derive(Clone, Copy)]
pub(super) enum Carrier {
    Ability(AbilityId),
    Effect(EffectId),
    BattleHungerMoveSpeedTalent,
}

#[derive(Clone)]
pub(super) struct CarrierIndex {
    by_ability: Box<[SlotBits]>,
    by_effect: Box<[SlotBits]>,
    battle_hunger_talent: SlotBits,
    // Previous rows let a changed component remove its old memberships, including after reuse.
    ability_rows: Vec<Vec<u16>>,
    effect_rows: Vec<Vec<u16>>,
    scratch: Vec<u16>,
}

impl CarrierIndex {
    pub(super) fn new() -> Self {
        let entries = |count| vec![SlotBits::with_capacity(INITIAL_SLOT_CAPACITY); count];
        Self {
            by_ability: entries(dotaoss_core::ABILITY_COUNT).into_boxed_slice(),
            by_effect: entries(dotaoss_core::EFFECT_COUNT).into_boxed_slice(),
            battle_hunger_talent: SlotBits::with_capacity(INITIAL_SLOT_CAPACITY),
            ability_rows: vec![Vec::new(); INITIAL_SLOT_CAPACITY],
            effect_rows: vec![Vec::new(); INITIAL_SLOT_CAPACITY],
            scratch: Vec::with_capacity(dotaoss_core::rules::MAX_MODIFIERS_PER_UNIT),
        }
    }

    pub(super) fn reserve(&mut self, slot: Index) {
        let needed = slot.0 as usize + 1;
        if needed <= self.ability_rows.len() {
            return;
        }
        let slots = needed.next_power_of_two();
        self.ability_rows.resize_with(slots, Vec::new);
        self.effect_rows.resize_with(slots, Vec::new);
        self.battle_hunger_talent.reserve_slots(slots);
        for bits in self.by_ability.iter_mut().chain(self.by_effect.iter_mut()) {
            bits.reserve_slots(slots);
        }
    }

    fn bits(&self, carrier: Carrier) -> &SlotBits {
        match carrier {
            Carrier::Ability(id) => &self.by_ability[usize::from(id.0)],
            Carrier::Effect(id) => &self.by_effect[usize::from(id.0)],
            Carrier::BattleHungerMoveSpeedTalent => &self.battle_hunger_talent,
        }
    }

    pub(super) fn any(&self, carrier: Carrier) -> bool {
        !self.bits(carrier).is_empty()
    }

    fn replace(index: &mut [SlotBits], rows: &mut [Vec<u16>], slot: Index, current: &mut Vec<u16>) {
        current.sort_unstable();
        current.dedup();
        let old = &mut rows[slot.0 as usize];
        if *old != *current {
            for &id in old.iter().filter(|id| current.binary_search(id).is_err()) {
                index[usize::from(id)].set(slot, false);
            }
            for &id in current.iter().filter(|id| old.binary_search(id).is_err()) {
                index[usize::from(id)].set(slot, true);
            }
            old.clear();
            old.extend_from_slice(current);
        }
        current.clear();
    }
}

impl World {
    /// Includes changed rows so freshly applied effects count before the next index refresh.
    /// Callers confirm the live modifier as candidates can include stale memberships.
    pub(crate) fn effect_candidates(&self, effect: EffectId) -> impl Iterator<Item = Entity> + '_ {
        self.carriers
            .bits(Carrier::Effect(effect))
            .ones()
            .chain(self.modifiers.changed_slots())
            .filter_map(|slot| self.entities.at_slot(slot))
    }

    /// Refreshes the 128-bit active-kit presence bitset whenever hero or ability membership changed.
    #[inline]
    pub(crate) fn sync_active_heroes(&mut self) {
        if self.active_heroes.initialized
            && !self.hero.has_changes()
            && !self.hero.has_stat_changes()
            && !self.abilities.has_changes()
            && self.entities.freed_slots().next().is_none()
            && self.active_heroes.seats_len == self.seats.len()
            && self.active_heroes.drafted == self.drafted_kits.enabled
        {
            return;
        }
        self.rebuild_active_heroes();
    }

    #[inline(never)]
    fn rebuild_active_heroes(&mut self) {
        let mut next = HeroBitset {
            bits: KitMask::EMPTY,
            foreign_kits: self.drafted_kits.enabled,
            seats_len: self.seats.len(),
            drafted: self.drafted_kits.enabled,
            initialized: true,
        };
        for seat in &self.seats {
            next.record_hero(seat.hero);
        }
        for (entity, &hero) in self.hero.iter() {
            if self.entities.contains(entity) {
                next.record_hero(hero);
            }
        }
        for (entity, book) in self.abilities.iter() {
            if self.entities.contains(entity) {
                for slot in &book.slots {
                    next.record_mask(ability_kit_mask(slot.id));
                }
            }
        }
        if next.bits == KitMask::EMPTY {
            next.foreign_kits = true;
        }
        self.active_heroes = next;
    }

    /// Fold writes made through the component tables before a consumer reads the index.
    pub(super) fn sync_carriers(&mut self) {
        self.sync_active_heroes();
        let index = &mut self.carriers;
        for slot in self
            .abilities
            .changed_slots()
            .chain(self.hero.changed_slots())
            .chain(self.entities.freed_slots())
        {
            let entity = self.entities.at_slot(slot);
            index.battle_hunger_talent.set(
                slot,
                entity
                    .and_then(|unit| self.abilities.get(unit))
                    .is_some_and(|book| {
                        book.has_talent(dotaoss_core::Talent::BattleHungerMoveSpeed)
                    }),
            );
            if let Some(entity) = entity {
                index
                    .scratch
                    .extend(ability_ids(&self.abilities, &self.hero, entity));
            }
            CarrierIndex::replace(
                &mut index.by_ability,
                &mut index.ability_rows,
                slot,
                &mut index.scratch,
            );
        }
        self.abilities.clear_changes();
        self.hero.clear_changes();
        for slot in self
            .modifiers
            .changed_slots()
            .chain(self.entities.freed_slots())
        {
            if let Some(entity) = self.entities.at_slot(slot)
                && let Some(row) = self.modifiers.get(entity)
            {
                index
                    .scratch
                    .extend(row.active().map(|held| held.effect_id().0));
            }
            CarrierIndex::replace(
                &mut index.by_effect,
                &mut index.effect_rows,
                slot,
                &mut index.scratch,
            );
        }
        self.modifiers.clear_changes();
        self.entities.clear_freed_slots();
    }

    /// Snapshot the carriers in the caller's existing entity order.
    pub(super) fn snapshot_carrier(&mut self, key: Carrier, backwards: bool) -> Vec<Entity> {
        self.sync_carriers();
        let mut entities = self.entity_scratch.take();
        entities.extend(
            self.carriers
                .bits(key)
                .ones()
                .filter_map(|slot| self.entities.at_slot(slot)),
        );
        if backwards {
            entities.reverse();
        }
        entities
    }

    #[cfg(test)]
    pub(super) fn assert_carrier_index(&mut self) {
        self.sync_carriers();
        let mut ability_count = 0;
        let mut effect_count = 0;
        let mut talent_count = 0;
        for entity in self.entities.iter() {
            let slot = entity.index();
            let has_talent = self
                .abilities
                .get(entity)
                .is_some_and(|book| book.has_talent(dotaoss_core::Talent::BattleHungerMoveSpeed));
            assert_eq!(
                self.carriers.battle_hunger_talent.contains(slot),
                has_talent
            );
            talent_count += usize::from(has_talent);
            ability_count += assert_carrier_row(
                &self.carriers.by_ability,
                &mut self.carriers.scratch,
                slot,
                ability_ids(&self.abilities, &self.hero, entity),
            );
            effect_count += assert_carrier_row(
                &self.carriers.by_effect,
                &mut self.carriers.scratch,
                slot,
                self.modifiers
                    .get(entity)
                    .into_iter()
                    .flat_map(|row| row.active().map(|held| held.effect_id().0)),
            );
        }
        assert_eq!(
            self.carriers
                .by_ability
                .iter()
                .map(SlotBits::len)
                .sum::<usize>(),
            ability_count,
            "ability carriers"
        );
        assert_eq!(
            self.carriers
                .by_effect
                .iter()
                .map(SlotBits::len)
                .sum::<usize>(),
            effect_count,
            "effect carriers"
        );
        assert_eq!(
            self.carriers.battle_hunger_talent.len(),
            talent_count,
            "talent carriers"
        );
        let mut expected_heroes = HeroBitset::default();
        for seat in &self.seats {
            expected_heroes.record_hero(seat.hero);
        }
        for (entity, &hero) in self.hero.iter() {
            if self.entities.contains(entity) {
                expected_heroes.record_hero(hero);
            }
        }
        for (entity, book) in self.abilities.iter() {
            if self.entities.contains(entity) {
                for slot in &book.slots {
                    expected_heroes.record_mask(ability_kit_mask(slot.id));
                }
            }
        }
        assert_eq!(
            self.active_heroes.raw_bits(),
            expected_heroes.raw_bits(),
            "active hero bitset"
        );
    }
}

#[cfg(test)]
fn assert_carrier_row(
    index: &[SlotBits],
    scratch: &mut Vec<u16>,
    slot: Index,
    expected: impl Iterator<Item = u16>,
) -> usize {
    scratch.extend(expected);
    scratch.sort_unstable();
    scratch.dedup();
    for &id in scratch.iter() {
        assert!(
            index[usize::from(id)].contains(slot),
            "missing carrier {slot:?} for {id}"
        );
    }
    let count = scratch.len();
    scratch.clear();
    count
}

fn ability_ids<'a>(
    abilities: &'a Table<crate::game::AbilityBook>,
    heroes: &Table<dotaoss_proto::HeroId>,
    entity: Entity,
) -> impl Iterator<Item = u16> + 'a {
    let innate = heroes
        .get(entity)
        .and_then(|&hero| dotaoss_core::hero_def(hero))
        .and_then(|def| def.innate);
    abilities
        .get(entity)
        .into_iter()
        .flat_map(|book| book.active_entries().map(|(_, held)| held))
        .filter(|slot| {
            slot.level > 0
                || matches!(
                    slot.id,
                    AbilityId::FLAK_CANNON | AbilityId::GLIMPSE | AbilityId::SPELL_STEAL
                )
        })
        .map(|slot| slot.id.0)
        .chain(innate.map(|id| id.0))
}

pub(super) struct EntityScratch {
    available: Vec<Vec<Entity>>,
    capacity: usize,
}

impl Clone for EntityScratch {
    fn clone(&self) -> Self {
        Self {
            available: (0..4).map(|_| Vec::with_capacity(self.capacity)).collect(),
            capacity: self.capacity,
        }
    }
}

impl EntityScratch {
    pub(super) fn new() -> Self {
        Self {
            available: (0..4)
                .map(|_| Vec::with_capacity(INITIAL_SLOT_CAPACITY))
                .collect(),
            capacity: INITIAL_SLOT_CAPACITY,
        }
    }

    pub(super) fn reserve(&mut self, slot: Index) {
        let needed = slot.0 as usize + 1;
        if needed > self.capacity {
            self.capacity = needed.next_power_of_two();
            for buffer in &mut self.available {
                buffer.reserve(self.capacity);
            }
        }
    }

    pub(super) fn take(&mut self) -> Vec<Entity> {
        self.available
            .pop()
            .unwrap_or_else(|| Vec::with_capacity(self.capacity))
    }

    pub(super) fn recycle(&mut self, mut entities: Vec<Entity>) {
        entities.clear();
        entities.reserve(self.capacity);
        self.available.push(entities);
    }
}
