//! Key indexes in Lua's byte-string order. Catalogue rows stay in wire ID order.

use dotaoss_proto::{AbilityId, ItemId};

type Entry = (&'static [u8], u16);

struct Index<const N: usize> {
    entries: [Entry; N],
    len: usize,
}

impl<const N: usize> Index<N> {
    const fn empty() -> Self {
        Self {
            entries: [(b"", 0); N],
            len: 0,
        }
    }

    const fn push(&mut self, key: &'static str, id: u16) {
        self.entries[self.len] = (key.as_bytes(), id);
        self.len += 1;
    }

    // Stable merge sort preserves the first catalogue row for duplicate keys.
    const fn sorted(mut self) -> Self {
        let mut merged = self.entries;
        let mut width = 1;
        while width < self.len {
            let mut start = 0;
            while start < self.len {
                let middle = minimum(start + width, self.len);
                let end = minimum(middle + width, self.len);
                let (mut left, mut right) = (start, middle);
                let mut out = start;
                while out < end {
                    if right == end
                        || (left < middle
                            && less_or_equal(self.entries[left].0, self.entries[right].0))
                    {
                        merged[out] = self.entries[left];
                        left += 1;
                    } else {
                        merged[out] = self.entries[right];
                        right += 1;
                    }
                    out += 1;
                }
                start = end;
            }
            self.entries = merged;
            width *= 2;
        }
        self
    }

    fn find(&self, key: &[u8]) -> Option<u16> {
        let entries = &self.entries[..self.len];
        let position = entries.partition_point(|&(name, _)| name < key);
        entries
            .get(position)
            .filter(|&&(name, _)| name == key)
            .map(|&(_, id)| id)
    }
}

const fn minimum(a: usize, b: usize) -> usize {
    if a < b { a } else { b }
}

const fn less_or_equal(a: &[u8], b: &[u8]) -> bool {
    let mut index = 0;
    while index < a.len() && index < b.len() {
        if a[index] != b[index] {
            return a[index] < b[index];
        }
        index += 1;
    }
    a.len() <= b.len()
}

static ITEMS: Index<{ dotaoss_core::ITEM_COUNT }> = {
    let rows = &dotaoss_core::ITEMS;
    let mut index = Index::empty();
    let mut position = 0;
    while position < rows.len() {
        let row = &rows[position];
        if !row.retired {
            index.push(row.key, row.id.0);
        }
        position += 1;
    }
    index.sorted()
};

static ABILITIES: Index<{ dotaoss_core::ABILITY_COUNT }> = {
    let rows = &dotaoss_core::ABILITIES;
    let mut index = Index::empty();
    let mut position = 0;
    while position < rows.len() {
        let row = &rows[position];
        if !row.key.is_empty() {
            index.push(row.key, row.id.0);
        }
        position += 1;
    }
    index.sorted()
};

// The binary partition plus one equality check, using the full catalogue as a bound.
pub(crate) const ITEM_LOOKUP_FUEL: u64 = dotaoss_core::ITEM_COUNT.ilog2() as u64 + 3;
pub(crate) const ABILITY_LOOKUP_FUEL: u64 = dotaoss_core::ABILITY_COUNT.ilog2() as u64 + 3;

pub(crate) fn item_by_key(key: &[u8]) -> Option<ItemId> {
    ITEMS.find(key).map(ItemId)
}

pub(crate) fn ability_by_key(key: &[u8]) -> Option<AbilityId> {
    ABILITIES.find(key).map(AbilityId)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_match_catalogue_order_lookups_for_every_key() {
        let items = &dotaoss_core::ITEMS;
        let abilities = &dotaoss_core::ABILITIES;
        for key in items
            .iter()
            .map(|row| row.key)
            .chain(["", "!", "item_missing", "~"])
        {
            assert_eq!(
                item_by_key(key.as_bytes()),
                dotaoss_core::item_by_key(key),
                "{key}"
            );
        }
        for key in abilities
            .iter()
            .map(|row| row.key)
            .chain(["", "!", "no_such_ability", "~"])
        {
            let expected = abilities
                .iter()
                .find(|row| !row.key.is_empty() && row.key == key);
            assert_eq!(
                ability_by_key(key.as_bytes()),
                expected.map(|row| row.id),
                "{key}"
            );
        }
        assert_eq!(item_by_key(b"\xff"), None);
        assert_eq!(ability_by_key(b"\xff"), None);
    }
}
