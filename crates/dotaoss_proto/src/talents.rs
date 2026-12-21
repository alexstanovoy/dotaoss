//! The learned talent slots used by hero rules.

use crate::TalentSlot;
use serde::{Deserialize, Serialize};

/// A set of a hero's talent slots: bit `n` holds [`TalentSlot`]`(n)`.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct Talents {
    /// The raw bits.
    pub bits: u8,
}

const _: () = assert!(TalentSlot::COUNT as u32 == u8::BITS);

impl Talents {
    /// Whether the set holds a slot.
    pub const fn has(self, slot: TalentSlot) -> bool {
        match 1u8.checked_shl(slot.index() as u32) {
            Some(mask) => self.bits & mask != 0,
            None => false,
        }
    }

    /// The set with a slot added, or `None` when `slot` is past [`TalentSlot::COUNT`].
    pub const fn with(self, slot: TalentSlot) -> Option<Talents> {
        match 1u8.checked_shl(slot.index() as u32) {
            Some(mask) => Some(Talents {
                bits: self.bits | mask,
            }),
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn talents_with_is_total_over_all_u8_slots() {
        let empty = Talents::default();
        for index in 0..TalentSlot::COUNT {
            let slot = TalentSlot::new(index).expect("in-range talent slot");
            let added = empty.with(slot).expect("in-range talent slot");
            assert!(added.has(slot));
            assert_eq!(added.bits, 1u8 << index);
        }
        for index in TalentSlot::COUNT..=u8::MAX {
            assert_eq!(TalentSlot::new(index), None);
            let slot = TalentSlot::from_raw(index);
            assert_eq!(empty.with(slot), None);
            assert!(!Talents { bits: u8::MAX }.has(slot));
        }
    }
}
