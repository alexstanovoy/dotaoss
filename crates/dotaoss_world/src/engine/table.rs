//! Component storage: one table per kind of component.

use crate::engine::{Entity, Generation, INITIAL_SLOT_CAPACITY, Index, SlotBits};

/// One slot's worth of a component.
#[derive(Clone)]
struct Slot<T> {
    /// The generation of the entity the value was written for.
    generation: Generation,
    value: T,
}

#[derive(Clone)]
struct TableTracking {
    changes: Option<SlotBits>,
    stat_changes: Option<SlotBits>,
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
    /// Optional dirty-tracking bitsets, allocated only for tracked tables so the
    /// ~75 untracked tables on [`World`] pay 8 B instead of 64 B inline.
    tracking: Option<Box<TableTracking>>,
    /// Number of occupied (`Some`) slots in `slots` for O(1) `is_empty()`.
    occupied: u32,
}

const _: () = assert!(std::mem::size_of::<Table<u8>>() <= 40);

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
            tracking: None,
            occupied: 0,
        }
    }

    /// Tracks slots exposed for mutation so derived indexes can read the final rows.
    pub(crate) fn tracked() -> Self {
        Self {
            tracking: Some(Box::new(TableTracking {
                changes: Some(SlotBits::with_capacity(INITIAL_SLOT_CAPACITY)),
                stat_changes: None,
            })),
            ..Self::new()
        }
    }

    pub(crate) fn stat_tracked() -> Self {
        Self {
            tracking: Some(Box::new(TableTracking {
                changes: None,
                stat_changes: Some(SlotBits::with_capacity(INITIAL_SLOT_CAPACITY)),
            })),
            ..Self::new()
        }
    }

    pub(crate) fn stat_and_index_tracked() -> Self {
        Self {
            tracking: Some(Box::new(TableTracking {
                changes: Some(SlotBits::with_capacity(INITIAL_SLOT_CAPACITY)),
                stat_changes: Some(SlotBits::with_capacity(INITIAL_SLOT_CAPACITY)),
            })),
            ..Self::new()
        }
    }

    pub(crate) fn stat_changed_slots(&self) -> impl Iterator<Item = Index> + '_ {
        self.tracking
            .as_deref()
            .and_then(|tracking| tracking.stat_changes.as_ref())
            .into_iter()
            .filter(|bits| !bits.is_empty())
            .flat_map(SlotBits::ones)
    }

    #[inline]
    pub(crate) fn has_stat_changes(&self) -> bool {
        self.tracking
            .as_deref()
            .and_then(|tracking| tracking.stat_changes.as_ref())
            .is_some_and(|bits| !bits.is_empty())
    }

    #[inline]
    pub(crate) fn has_changes(&self) -> bool {
        self.tracking
            .as_deref()
            .and_then(|tracking| tracking.changes.as_ref())
            .is_some_and(|bits| !bits.is_empty())
    }

    pub(crate) fn stat_changed(&self, slot: Index) -> bool {
        self.tracking
            .as_deref()
            .and_then(|tracking| tracking.stat_changes.as_ref())
            .is_some_and(|bits| bits.contains(slot))
    }

    pub(crate) fn clear_stat_change(&mut self, slot: Index) {
        if let Some(bits) = self
            .tracking
            .as_deref_mut()
            .and_then(|tracking| tracking.stat_changes.as_mut())
            && bits.contains(slot)
        {
            bits.set(slot, false);
        }
    }

    pub(crate) fn clear_stat_changes(&mut self) {
        if let Some(bits) = self
            .tracking
            .as_deref_mut()
            .and_then(|tracking| tracking.stat_changes.as_mut())
        {
            bits.clear();
        }
    }

    pub(crate) fn changed_slots(&self) -> impl Iterator<Item = Index> + '_ {
        self.tracking
            .as_deref()
            .and_then(|tracking| tracking.changes.as_ref())
            .into_iter()
            .filter(|bits| !bits.is_empty())
            .flat_map(SlotBits::ones)
    }

    pub(crate) fn clear_changes(&mut self) {
        if let Some(changes) = self
            .tracking
            .as_deref_mut()
            .and_then(|tracking| tracking.changes.as_mut())
        {
            changes.clear();
        }
    }

    #[inline]
    pub(crate) fn mark_changed(&mut self, entity: Entity) {
        Self::mark_tracking(&mut self.tracking, entity.index());
    }

    #[inline]
    fn mark_tracking(tracking: &mut Option<Box<TableTracking>>, slot: Index) {
        if let Some(tracking) = tracking.as_deref_mut() {
            Self::mark(&mut tracking.changes, slot);
            Self::mark(&mut tracking.stat_changes, slot);
        }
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
        Self::mark_tracking(&mut self.tracking, entity.index());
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
        Self::mark_tracking(&mut self.tracking, entity.index());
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

/// Lazily allocated component table (`8 B` inline) for sparse or hero/spell-specific components.
///
/// Allocates no backing [`Table`] until its first write, keeping cold tables at 8 B inline on
/// [`World`](crate::game::World) and turning empty lookups, removals, and hashing into a single
/// pointer check.
#[derive(Clone)]
pub struct SparseTable<T>(Option<Box<Table<T>>>);

const _: () = assert!(std::mem::size_of::<SparseTable<u8>>() == std::mem::size_of::<usize>());

impl<T> Default for SparseTable<T> {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl<T> SparseTable<T> {
    /// An unallocated empty table.
    #[inline]
    pub const fn new() -> Self {
        Self(None)
    }

    #[inline]
    pub fn insert(&mut self, entity: Entity, value: T) -> Option<T> {
        self.0
            .get_or_insert_with(Box::default)
            .insert(entity, value)
    }

    #[inline]
    pub fn remove(&mut self, entity: Entity) -> Option<T> {
        self.0.as_deref_mut()?.remove(entity)
    }

    #[inline]
    pub fn get(&self, entity: Entity) -> Option<&T> {
        self.0.as_deref()?.get(entity)
    }

    #[inline]
    pub fn get_mut(&mut self, entity: Entity) -> Option<&mut T> {
        self.0.as_deref_mut()?.get_mut(entity)
    }

    #[inline]
    pub fn get_or_insert_with(&mut self, entity: Entity, open: impl FnOnce() -> T) -> &mut T {
        self.0
            .get_or_insert_with(Box::default)
            .get_or_insert_with(entity, open)
    }

    #[inline]
    pub fn contains(&self, entity: Entity) -> bool {
        self.0
            .as_deref()
            .is_some_and(|table| table.contains(entity))
    }

    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = (Entity, &T)> {
        self.0.as_deref().into_iter().flat_map(Table::iter)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.as_deref().is_none_or(Table::is_empty)
    }
}

impl<T: super::StateHash> SparseTable<T> {
    #[inline]
    pub(crate) fn hash_row(&self, entity: Entity, tag: u8, fnv: &mut super::Fnv) {
        if let Some(table) = self.0.as_deref() {
            table.hash_row(entity, tag, fnv);
        }
    }
}

/// Abstracts live-key iteration over both [`Table`] and [`SparseTable`].
pub(crate) trait TableKeys {
    fn push_live_keys(&self, allocator: &crate::engine::EntityAllocator, out: &mut Vec<Entity>);
}

impl<T> TableKeys for Table<T> {
    fn push_live_keys(&self, allocator: &crate::engine::EntityAllocator, out: &mut Vec<Entity>) {
        out.extend(
            self.iter()
                .map(|(entity, _)| entity)
                .filter(|&entity| allocator.contains(entity)),
        );
    }
}

impl<T> TableKeys for SparseTable<T> {
    fn push_live_keys(&self, allocator: &crate::engine::EntityAllocator, out: &mut Vec<Entity>) {
        if let Some(table) = self.0.as_deref() {
            table.push_live_keys(allocator, out);
        }
    }
}
