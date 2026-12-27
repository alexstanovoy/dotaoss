//! Juggernaut's abilities: Blade Fury, Healing Ward, Blade Dance, Bladeform, and Omnislash.

use dotaoss_core::rules;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, RejectReason};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

/// Patch 7.26c Omnislash target-search grace period (0.15s).
pub const OMNISLASH_GRACE_TICKS: u32 = (150 * rules::TICKS_PER_SECOND).div_ceil(1000);

/// Hero-relative elapsed ticks toward the next Bladeform stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct BladeformClock {
    pub unit: Entity,
    pub elapsed: u16,
    /// His level and his AoE bonus as it runs: with either changed it starts over (measured on
    /// build 7029).
    pub level: u8,
    pub aoe_bonus: i32,
}

/// Match-scoped Juggernaut runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x5A)]
pub struct JuggernautState {
    pub bladeform: Vec<BladeformClock>,
}

/// Whether `effect` carries Bladeform's percent-of-base-agility bonus (live or lingering).
pub const fn is_bladeform_effect(effect: Ef) -> bool {
    matches!(effect, Ef::BLADEFORM | Ef::BLADEFORM_LINGER)
}

impl World {
    /// Dota deactivates each of Blade Fury and Omnislash while the other runs (`IsActivated` is
    /// false): the order does nothing, spends no mana, starts no cooldown, and the running one
    /// keeps its whole duration.
    pub fn juggernaut_refusal(&self, jugg: Entity, ability: Ab) -> Option<RejectReason> {
        let deactivated = match ability {
            Ab::OMNISLASH => self.has_blade_fury(jugg),
            Ab::BLADE_FURY => self.has_omnislash(jugg),
            _ => false,
        };
        deactivated.then_some(RejectReason::Disabled)
    }
}
