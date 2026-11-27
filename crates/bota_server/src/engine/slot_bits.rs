//! A set of entity slots, iterated in canonical slot order.

use crate::engine::Index;

pub(crate) const INITIAL_SLOT_CAPACITY: usize = 512;

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct SlotBits {
    words: Vec<u64>,
    len: usize,
}

impl SlotBits {
    pub(crate) fn with_capacity(slots: usize) -> Self {
        let mut bits = Self::default();
        bits.reserve_slots(slots);
        bits
    }

    pub(crate) fn reserve_slots(&mut self, slots: usize) {
        let words = slots.div_ceil(64);
        if words > self.words.len() {
            self.words.resize(words, 0);
        }
    }

    /// Sets membership and reports whether it changed.
    pub(crate) fn set(&mut self, slot: Index, present: bool) -> bool {
        let slot = slot.0 as usize;
        let mask = 1 << (slot % 64);
        let word = &mut self.words[slot / 64];
        let before = *word;
        *word = if present {
            before | mask
        } else {
            before & !mask
        };
        if *word == before {
            return false;
        }
        self.len += usize::from(present);
        self.len -= usize::from(!present);
        true
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn clear(&mut self) {
        if !self.is_empty() {
            self.words.fill(0);
            self.len = 0;
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    #[cfg(test)]
    pub(crate) fn contains(&self, slot: Index) -> bool {
        let slot = slot.0 as usize;
        self.words
            .get(slot / 64)
            .is_some_and(|word| word & (1 << (slot % 64)) != 0)
    }

    pub(crate) fn ones(&self) -> impl Iterator<Item = Index> + '_ {
        self.words.iter().enumerate().flat_map(|(base, &word)| {
            let mut pending = word;
            std::iter::from_fn(move || {
                if pending == 0 {
                    return None;
                }
                let bit = pending.trailing_zeros();
                pending &= pending - 1;
                Some(Index(base as u32 * 64 + bit))
            })
        })
    }
}
