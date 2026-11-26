//! World-level deterministic state for Visage's Soul Assumption damage charges,
//! Gravekeeper's Cloak layer recovery timers, and delayed Stone Form drops.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::AbilityId;

use crate::engine::{Fnv, StateHash, state_hash};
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoulDamageEntry {
    pub owner: Entity,
    pub amount: i32,
    pub remaining_ticks: u32,
}

state_hash!(SoulDamageEntry {
    owner,
    amount,
    remaining_ticks
});

/// One lost Gravekeeper's Cloak layer recovering on a timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloakRecovery {
    pub owner: Entity,
    pub remaining_ticks: u32,
}

state_hash!(CloakRecovery {
    owner,
    remaining_ticks
});

/// A delayed Stone Form drop (either Familiar Stone Form or Shard self-cast Stone Form).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

state_hash!(PendingStoneForm {
    owner,
    unit,
    ability,
    delay_left,
    stun_radius,
    stun_damage,
    damage_amp_bp,
    stun_ticks,
    stone_ticks,
    hp_regen_tenths
});

/// A Familiar returning to its owner after a four-second delay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FamiliarRecall {
    pub owner: Entity,
    pub unit: Entity,
    pub at_tick: u32,
}

state_hash!(FamiliarRecall {
    owner,
    unit,
    at_tick
});

/// Match-scoped Visage runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VisageState {
    pub soul_damage: Vec<SoulDamageEntry>,
    pub cloak_recoveries: Vec<CloakRecovery>,
    pub pending_stone_forms: Vec<PendingStoneForm>,
    pub recalls: Vec<FamiliarRecall>,
}

impl StateHash for VisageState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.soul_damage.is_empty()
            && self.cloak_recoveries.is_empty()
            && self.pending_stone_forms.is_empty()
            && self.recalls.is_empty()
        {
            return;
        }
        fnv.u8(0x9f);
        self.soul_damage.state_hash(fnv);
        self.cloak_recoveries.state_hash(fnv);
        self.pending_stone_forms.state_hash(fnv);
        self.recalls.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for VisageState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            soul_damage: vec![SoulDamageEntry {
                owner: Entity::low(),
                amount: 150,
                remaining_ticks: 180,
            }],
            cloak_recoveries: vec![CloakRecovery {
                owner: Entity::low(),
                remaining_ticks: 120,
            }],
            recalls: vec![FamiliarRecall {
                owner: Entity::low(),
                unit: Entity::high(),
                at_tick: 120,
            }],
            pending_stone_forms: vec![PendingStoneForm {
                owner: Entity::low(),
                unit: Entity::high(),
                ability: AbilityId::SUMMON_FAMILIARS_STONE_FORM,
                delay_left: 17,
                stun_radius: 375,
                stun_damage: 100,
                damage_amp_bp: 10_000,
                stun_ticks: 30,
                stone_ticks: 180,
                hp_regen_tenths: 1500,
            }],
        }
    }
}
