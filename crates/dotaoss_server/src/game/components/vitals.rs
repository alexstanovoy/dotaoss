//! Health and mana.

use dotaoss_proto::Fixed;

use crate::engine::{Specimen, StateHash};

/// Health an entity has left, held finer than a whole point. The maximum
/// is in [`Stats`].
///
/// [`Stats`]: crate::game::Stats
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Health {
    /// Health now. At or below zero the entity is dead.
    pub hp: Fixed,
}

/// Mana an entity has left, held the same way as [`Health`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Mana {
    pub mana: Fixed,
    #[state_hash(ext = 0x5F)]
    pub(crate) tether_restoration: Option<Fixed>,
}

impl Mana {
    pub const fn new(mana: Fixed) -> Self {
        Self {
            mana,
            tether_restoration: None,
        }
    }

    /// Records the requested restoration for Tether, which shares even at full mana.
    pub(crate) fn restore(&mut self, amount: Fixed, maximum: Fixed) -> Fixed {
        if let Some(pending) = &mut self.tether_restoration
            && amount > Fixed::ZERO
        {
            pending.raw = pending.raw.saturating_add(amount.raw);
        }
        self.restore_without_tether(amount, maximum)
    }

    pub(crate) fn restore_without_tether(&mut self, amount: Fixed, maximum: Fixed) -> Fixed {
        let before = self.mana;
        self.mana.raw = before
            .raw
            .saturating_add(amount.raw)
            .min(maximum.raw.max(before.raw));
        self.mana - before
    }
}
