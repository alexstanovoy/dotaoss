//! Which items a match plays with.

use dotaoss_proto::ItemId;

use crate::{ITEM_COUNT, ItemDef, item_def, sold, sold_items};

/// The items a match plays with: the first so many ids of this build's
/// catalogue. Only ever one this build holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Catalogue {
    items: u16,
}

impl Catalogue {
    /// Every item this build holds.
    pub const FULL: Catalogue = Catalogue {
        items: ITEM_COUNT as u16,
    };

    /// The first `items` ids of this build's catalogue; none past its end.
    pub const fn first(items: u16) -> Option<Catalogue> {
        if items as usize <= ITEM_COUNT {
            Some(Catalogue { items })
        } else {
            None
        }
    }

    /// How many item ids it holds.
    pub const fn items(self) -> u16 {
        self.items
    }

    /// Whether it holds `item`.
    pub const fn holds(self, item: ItemId) -> bool {
        item.0 < self.items
    }

    /// What it holds under `item`, unless the item is retired.
    pub fn item(self, item: ItemId) -> Option<&'static ItemDef> {
        item_def(item).filter(|_| self.holds(item))
    }

    /// What a shop of a match on it sells under `item`, as [`sold`] says.
    pub fn sold(self, item: ItemId) -> Option<&'static ItemDef> {
        sold(item).filter(|_| self.holds(item))
    }

    /// Whether a shop of a match on it sells every one of `parts`. A purchase whose plan takes a
    /// part past the catalogue (Falcon Blade in the first 98 items lacks its recipe) is refused
    /// before anything is placed, paid for or taken off a shelf.
    pub fn sells_every(self, parts: &[ItemId]) -> bool {
        parts.iter().all(|part| self.sold(*part).is_some())
    }

    /// Every item a shop of a match on it sells, in id order.
    pub fn sold_items(self) -> impl Iterator<Item = ItemId> {
        sold_items().filter(move |item| self.holds(*item))
    }
}

#[cfg(test)]
mod closure_tests {
    use super::*;

    #[test]
    fn every_advertised_prefix_sells_every_part_a_purchase_it_sells_plans() {
        for catalogue in [
            Catalogue::FULL,
            Catalogue::first(55).expect("pinned prefix"),
        ] {
            for item in catalogue.sold_items() {
                let def = item_def(item).expect("sold");
                let parts = crate::purchase_parts(item, &[], def.mode);
                assert!(
                    catalogue.sells_every(&parts),
                    "{} of {} items plans a part past it: {parts:?}",
                    def.key,
                    catalogue.items(),
                );
            }
        }
    }

    #[test]
    fn a_prefix_short_of_a_recipe_sells_the_item_but_not_every_part() {
        let falcon = Catalogue::first(ItemId::FALCON_BLADE.0 + 1).expect("prefix");
        let parts = crate::purchase_parts(ItemId::FALCON_BLADE, &[], None);
        assert!(falcon.sold(ItemId::FALCON_BLADE).is_some());
        assert!(!falcon.sells_every(&parts));
        assert!(Catalogue::FULL.sells_every(&parts));
    }
}
