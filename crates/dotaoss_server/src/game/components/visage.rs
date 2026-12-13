//! World-level deterministic state for Visage's Soul Assumption damage charges,
//! Gravekeeper's Cloak layer recovery timers, and delayed Stone Form drops.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::AbilityId;

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Hard per-owner cap on active Visage Familiars.
pub const MAX_FAMILIARS_PER_OWNER: usize = 3;

/// Hard per-owner cap on tracked Soul Assumption damage entries.
pub const MAX_SOUL_ENTRIES_PER_OWNER: usize = 64;

/// Hard per-owner cap on active Gravekeeper's Cloak recovery timers.
pub const MAX_CLOAK_RECOVERIES_PER_OWNER: usize = 4;

/// Maximum concurrent pending Stone Form drops across a match.
pub const MAX_PENDING_STONE_FORMS: usize = 16;

/// One hero-damage event tracked toward Soul Assumption charges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SoulDamageEntry {
    pub owner: Entity,
    pub amount: dotaoss_proto::Fixed,
    pub remaining_ticks: u32,
}

/// One lost Gravekeeper's Cloak layer recovering on a timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CloakRecovery {
    pub owner: Entity,
    pub remaining_ticks: u32,
}

/// A delayed Stone Form drop (either Familiar Stone Form or Shard self-cast Stone Form).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingStoneForm {
    pub owner: Entity,
    pub unit: Entity,
    pub ability: AbilityId,
    pub delay_left: u16,
    pub stun_radius: i32,
    pub stun_damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub stone_ticks: u32,
    pub hp_regen_tenths: i16,
}

/// A Familiar returning to its owner after a four-second delay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FamiliarRecall {
    pub owner: Entity,
    pub unit: Entity,
    pub at_tick: u32,
}

/// Match-scoped Visage runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x9f)]
pub struct VisageState {
    pub soul_damage: Vec<SoulDamageEntry>,
    pub cloak_recoveries: Vec<CloakRecovery>,
    pub pending_stone_forms: Vec<PendingStoneForm>,
    pub recalls: Vec<FamiliarRecall>,
}

impl VisageState {
    pub fn is_idle(&self) -> bool {
        let Self {
            soul_damage,
            cloak_recoveries,
            pending_stone_forms,
            recalls,
        } = self;
        soul_damage.is_empty()
            && cloak_recoveries.is_empty()
            && pending_stone_forms.is_empty()
            && recalls.is_empty()
    }
}
