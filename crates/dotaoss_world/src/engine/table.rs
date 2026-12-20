//! Component storage: one table per kind of component.

use crate::engine::{Entity, Generation, INITIAL_SLOT_CAPACITY, Index, SlotBits};

/// One slot's worth of a component.
#[derive(Clone)]
struct Slot<T> {
    /// The generation of the entity the value was written for.
    generation: Generation,
    value: T,
}

/// A component held by some of the entities, looked up by [`Entity`].
///
/// A slot keeps the generation it was written with, so a value a dead entity
/// left behind never reads back as the next tenant's. The table does not know
/// which entities are live: it answers only about the handle it is given, and
/// walking every entity is [`EntityAllocator::iter`] plus a lookup here.
///
/// [`EntityAllocator::iter`]: crate::engine::EntityAllocator::iter
#[derive(Clone)]
pub struct Table<T> {
    /// One entry per slot the table has ever been written for, indexed by
    /// [`Entity::index`]. `None` where nothing was ever written.
    slots: Vec<Option<Slot<T>>>,
    /// Number of occupied (`Some`) slots in `slots` for O(1) `is_empty()`.
    occupied: u32,
    changes: Option<SlotBits>,
    stat_changes: Option<SlotBits>,
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Table<T> {
    /// A table holding nothing.
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            occupied: 0,
            changes: None,
            stat_changes: None,
        }
    }

    /// Tracks slots exposed for mutation so derived indexes can read the final rows.
    pub(crate) fn tracked() -> Self {
        Self {
            changes: Some(SlotBits::with_capacity(INITIAL_SLOT_CAPACITY)),
            ..Self::new()
        }
    }

    pub(crate) fn stat_tracked() -> Self {
        Self {
            stat_changes: Some(SlotBits::with_capacity(INITIAL_SLOT_CAPACITY)),
            ..Self::new()
        }
    }

    pub(crate) fn stat_and_index_tracked() -> Self {
        Self {
            changes: Some(SlotBits::with_capacity(INITIAL_SLOT_CAPACITY)),
            ..Self::stat_tracked()
        }
    }

    pub(crate) fn stat_changed_slots(&self) -> impl Iterator<Item = Index> + '_ {
        self.stat_changes
            .iter()
            .filter(|bits| !bits.is_empty())
            .flat_map(SlotBits::ones)
    }

    #[inline]
    pub(crate) fn has_stat_changes(&self) -> bool {
        self.stat_changes.as_ref().is_some_and(|bits| !bits.is_empty())
    }

    #[inline]
    pub(crate) fn has_changes(&self) -> bool {
        self.changes.as_ref().is_some_and(|bits| !bits.is_empty())
    }

    pub(crate) fn stat_changed(&self, slot: Index) -> bool {
        self.stat_changes
            .as_ref()
            .is_some_and(|bits| bits.contains(slot))
    }

    pub(crate) fn clear_stat_change(&mut self, slot: Index) {
        if let Some(bits) = &mut self.stat_changes
            && bits.contains(slot)
        {
            bits.set(slot, false);
        }
    }

    pub(crate) fn clear_stat_changes(&mut self) {
        if let Some(bits) = &mut self.stat_changes {
            bits.clear();
        }
    }

    pub(crate) fn changed_slots(&self) -> impl Iterator<Item = Index> + '_ {
        self.changes
            .iter()
            .filter(|bits| !bits.is_empty())
            .flat_map(SlotBits::ones)
    }

    pub(crate) fn clear_changes(&mut self) {
        if let Some(changes) = &mut self.changes {
            changes.clear();
        }
    }

    pub(crate) fn mark_changed(&mut self, entity: Entity) {
        Self::mark(&mut self.changes, entity.index());
        Self::mark(&mut self.stat_changes, entity.index());
    }

    fn mark(changes: &mut Option<SlotBits>, slot: Index) {
        if let Some(changes) = changes {
            changes.reserve_slots(slot.0 as usize + 1);
            changes.set(slot, true);
        }
    }

    /// Gives the entity this component, returning what it held before.
    ///
    /// Anything left in the slot by an earlier tenant is dropped.
    pub fn insert(&mut self, entity: Entity, value: T) -> Option<T> {
        self.mark_changed(entity);
        self.insert_untracked(entity, value)
    }

    pub(crate) fn insert_untracked(&mut self, entity: Entity, value: T) -> Option<T> {
        let index = entity.index().0 as usize;
        if index >= self.slots.len() {
            self.slots.resize_with(index + 1, || None);
        }
        let slot = &mut self.slots[index];
        if let Some(held) = slot
            && held.generation == entity.generation()
        {
            return Some(std::mem::replace(&mut held.value, value));
        }
        debug_assert!(
            slot.as_ref()
                .is_none_or(|held| held.generation <= entity.generation()),
            "writing for an entity that has already been replaced"
        );
        if slot.is_none() {
            self.occupied += 1;
        }
        *slot = Some(Slot {
            generation: entity.generation(),
            value,
        });
        None
    }

    /// Takes the component away from the entity, returning it.
    pub fn remove(&mut self, entity: Entity) -> Option<T> {
        let slot = self.slots.get_mut(entity.index().0 as usize)?;
        if slot
            .as_ref()
            .is_none_or(|held| held.generation != entity.generation())
        {
            return None;
        }
        Self::mark(&mut self.changes, entity.index());
        Self::mark(&mut self.stat_changes, entity.index());
        self.occupied -= 1;
        slot.take().map(|held| held.value)
    }

    /// The entity's component, if it has one.
    pub fn get(&self, entity: Entity) -> Option<&T> {
        let held = self.slots.get(entity.index().0 as usize)?.as_ref()?;
        (held.generation == entity.generation()).then_some(&held.value)
    }

    /// The entity's component, if it has one.
    pub fn get_mut(&mut self, entity: Entity) -> Option<&mut T> {
        let held = self.slots.get_mut(entity.index().0 as usize)?.as_mut()?;
        if held.generation != entity.generation() {
            return None;
        }
        Self::mark(&mut self.changes, entity.index());
        Self::mark(&mut self.stat_changes, entity.index());
        Some(&mut held.value)
    }

    /// Editors whose writes do not affect tracked projections, such as timer decrements
    /// where only expiry matters, can report significant changes separately.
    pub(crate) fn get_mut_untracked(&mut self, entity: Entity) -> Option<&mut T> {
        let held = self.slots.get_mut(entity.index().0 as usize)?.as_mut()?;
        (held.generation == entity.generation()).then_some(&mut held.value)
    }

    /// The entity's component, inserting `open()` if absent or stale from an earlier generation.
    pub fn get_or_insert_with(&mut self, entity: Entity, open: impl FnOnce() -> T) -> &mut T {
        self.mark_changed(entity);
        let index = entity.index().0 as usize;
        if index >= self.slots.len() {
            self.slots.resize_with(index + 1, || None);
        }
        let slot = &mut self.slots[index];
        if !slot
            .as_ref()
            .is_some_and(|held| held.generation == entity.generation())
        {
            if slot.is_none() {
                self.occupied += 1;
            }
            *slot = Some(Slot {
                generation: entity.generation(),
                value: open(),
            });
        }
        &mut slot.as_mut().expect("just inserted").value
    }

    /// Whether the entity has this component.
    pub fn contains(&self, entity: Entity) -> bool {
        self.get(entity).is_some()
    }

    /// Exclusive upper bound for a slot-ordered pass that removes rows.
    pub(crate) fn slot_bound(&self) -> usize {
        self.slots.len()
    }

    /// Stored components in slot order. Callers that keep components after
    /// despawn must check that the entity is still live.
    pub fn iter(&self) -> impl Iterator<Item = (Entity, &T)> {
        self.slots.iter().enumerate().filter_map(|(index, slot)| {
            let slot = slot.as_ref()?;
            let entity = Entity::from_parts(crate::engine::Index(index as u32), slot.generation);
            Some((entity, &slot.value))
        })
    }

    /// Whether nothing has ever been written, or everything written has been
    /// taken away. A slot left by a dead entity still counts as written.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.occupied == 0
    }
}

impl<T: super::StateHash> Table<T> {
    pub(crate) fn hash_row(&self, entity: Entity, tag: u8, fnv: &mut super::Fnv) {
        if let Some(row) = self.get(entity) {
            fnv.u8(tag);
            row.state_hash(fnv);
        }
    }
}
