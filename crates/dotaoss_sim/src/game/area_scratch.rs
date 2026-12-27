//! Reusable target lists. A snapshot can outlive the world borrow while a spell applies its effects.

use std::cell::RefCell;
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut, Range};
use std::rc::Rc;

use crate::engine::{INITIAL_SLOT_CAPACITY, Index, SlotBits};
use crate::game::Entity;

const INITIAL_BUFFERS: usize = 4;

struct AreaBuffer {
    entities: Vec<Entity>,
    seen: SlotBits,
}

impl AreaBuffer {
    fn new(capacity: usize) -> Self {
        Self {
            entities: Vec::with_capacity(capacity),
            seen: SlotBits::with_capacity(capacity),
        }
    }

    fn reserve(&mut self, capacity: usize) {
        self.entities.reserve(capacity);
        self.seen.reserve_slots(capacity);
    }
}

struct AreaPool {
    available: Vec<AreaBuffer>,
    capacity: usize,
}

thread_local! {
    static AREA_POOL: RefCell<AreaPool> = const { RefCell::new(AreaPool {
        available: Vec::new(),
        capacity: 0,
    }) };
}

impl AreaPool {
    fn reserve(&mut self, capacity: usize) {
        if capacity <= self.capacity {
            return;
        }
        if self.capacity == 0 {
            self.available = (0..INITIAL_BUFFERS)
                .map(|_| AreaBuffer::new(capacity))
                .collect();
        } else {
            for buffer in &mut self.available {
                buffer.reserve(capacity);
            }
        }
        self.capacity = capacity;
    }
}

/// A world's requested capacity. The gym moves worlds between workers, so the
/// buffers live on each worker thread and snapshots stay on the thread that took them.
#[derive(Clone)]
pub struct AreaScratch {
    capacity: usize,
}

impl AreaScratch {
    pub fn new() -> Self {
        AREA_POOL.with_borrow_mut(|pool| pool.reserve(INITIAL_SLOT_CAPACITY));
        Self {
            capacity: INITIAL_SLOT_CAPACITY,
        }
    }

    pub fn reserve(&mut self, slot: Index) {
        let needed = slot.0 as usize + 1;
        if needed > self.capacity {
            self.capacity = needed.next_power_of_two();
            AREA_POOL.with_borrow_mut(|pool| pool.reserve(self.capacity));
        }
    }

    pub fn take(&self) -> AreaTargets {
        AREA_POOL.with_borrow_mut(|pool| {
            pool.reserve(self.capacity);
            let buffer = pool
                .available
                .pop()
                .unwrap_or_else(|| AreaBuffer::new(pool.capacity));
            AreaTargets::new(buffer)
        })
    }

    pub fn try_take(&self) -> Option<AreaTargets> {
        AREA_POOL.with_borrow_mut(|pool| {
            if pool.capacity < self.capacity {
                return None;
            }
            pool.available.pop().map(AreaTargets::new)
        })
    }
}

impl Default for AreaScratch {
    fn default() -> Self {
        Self::new()
    }
}

pub struct AreaTargets {
    buffer: Option<AreaBuffer>,
    thread_bound: PhantomData<Rc<()>>,
}

impl AreaTargets {
    fn new(buffer: AreaBuffer) -> Self {
        Self {
            buffer: Some(buffer),
            thread_bound: PhantomData,
        }
    }
    pub fn push_unique(&mut self, entity: Entity) {
        let buffer = self.buffer.as_mut().expect("checked-out area buffer");
        if buffer.seen.set(entity.index(), true) {
            buffer.entities.push(entity);
        }
    }

    pub fn push(&mut self, entity: Entity) {
        self.buffer
            .as_mut()
            .expect("checked-out area buffer")
            .entities
            .push(entity);
    }

    pub fn truncate(&mut self, len: usize) {
        self.buffer
            .as_mut()
            .expect("checked-out area buffer")
            .entities
            .truncate(len);
    }

    pub fn retain(&mut self, keep: impl FnMut(&Entity) -> bool) {
        self.buffer
            .as_mut()
            .expect("checked-out area buffer")
            .entities
            .retain(keep);
    }

    pub fn swap_remove(&mut self, index: usize) -> Entity {
        self.buffer
            .as_mut()
            .expect("checked-out area buffer")
            .entities
            .swap_remove(index)
    }
}

impl Drop for AreaTargets {
    fn drop(&mut self) {
        let mut buffer = self.buffer.take().expect("checked-out area buffer");
        #[expect(
            clippy::let_underscore_must_use,
            reason = "thread-local pool may already be torn down during thread exit"
        )]
        let _ = AREA_POOL.try_with(|pool| {
            let mut pool = pool.borrow_mut();
            buffer.entities.clear();
            buffer.seen.clear();
            buffer.reserve(pool.capacity);
            pool.available.push(buffer);
        });
    }
}

impl Deref for AreaTargets {
    type Target = [Entity];

    fn deref(&self) -> &Self::Target {
        &self
            .buffer
            .as_ref()
            .expect("checked-out area buffer")
            .entities
    }
}

impl DerefMut for AreaTargets {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self
            .buffer
            .as_mut()
            .expect("checked-out area buffer")
            .entities
    }
}

impl IntoIterator for AreaTargets {
    type Item = Entity;
    type IntoIter = AreaIter;

    fn into_iter(self) -> AreaIter {
        AreaIter {
            range: 0..self.len(),
            targets: self,
        }
    }
}

impl<'a> IntoIterator for &'a AreaTargets {
    type Item = &'a Entity;
    type IntoIter = std::slice::Iter<'a, Entity>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

pub struct AreaIter {
    range: Range<usize>,
    targets: AreaTargets,
}

impl Iterator for AreaIter {
    type Item = Entity;

    fn next(&mut self) -> Option<Entity> {
        self.range.next().map(|index| self.targets[index])
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.range.size_hint()
    }
}

impl ExactSizeIterator for AreaIter {}

impl DoubleEndedIterator for AreaIter {
    fn next_back(&mut self) -> Option<Entity> {
        self.range.next_back().map(|index| self.targets[index])
    }
}
