//! Shadow Demon (`npc_dota_hero_shadow_demon`): Disruption, Disseminate,
//! Shadow Poison (+ Release), Demonic Cleanse (Aghanim's Shard),
//! Demonic Purge, and Menace innate.

use dotaoss_core::{ModFlags, ModifierKind as Mk, StatDelta};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{Dispel, IdleState, World};

/// Bounded DoS cap on concurrent Disruption banishments.
pub const MAX_DISRUPTIONS: usize = 16;
/// Bounded DoS cap on concurrent Disseminate links.
pub const MAX_DISSEMINATES: usize = 16;
/// Bounded DoS cap on concurrent Shadow Poison stack tracks.
pub const MAX_POISON_TRACKS: usize = 64;
/// Bounded DoS cap on concurrent Demonic Purge / Cleanse instances.
pub const MAX_DEMONIC_PURGES: usize = 32;

/// Active Disruption banishment waiting to spawn 2 illusions on expiry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DisruptionEntry {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub active: bool,
}

/// Active Disseminate damage-sharing link on a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DisseminateLink {
    pub caster: Entity,
    pub target: Entity,
    pub reflect_pct: i32,
    pub radius: i32,
}

/// Active Shadow Poison stack state on a victim for exponential burst detonation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShadowPoisonTrack {
    pub caster: Entity,
    pub victim: Entity,
    pub stacks: u8,
    pub stack_damage: i32,
    pub bonus_stack_damage: i32,
    pub max_multiply_stacks: u8,
}

/// Active Demonic Purge (enemy) or Demonic Cleanse (ally) instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DemonicPurgeEntry {
    pub caster: Entity,
    pub target: Entity,
    pub is_cleanse: bool,
    pub total_ticks: u16,
    pub ticks_left: u16,
    pub end_amount: i32,
    pub max_slow: i16,
    pub min_slow: i16,
    pub applies_break: bool,
    pub apply_poison: bool,
}

impl DemonicPurgeEntry {
    pub fn effect(self) -> Ef {
        if self.is_cleanse {
            Ef::SHADOW_DEMON_DEMONIC_CLEANSE
        } else {
            Ef::SHADOW_DEMON_PURGE_SLOW
        }
    }

    pub fn ability(self) -> Ab {
        if self.is_cleanse {
            Ab::DEMONIC_CLEANSE
        } else {
            Ab::DEMONIC_PURGE
        }
    }

    pub fn dispel(self) -> Dispel {
        if self.is_cleanse {
            Dispel::Debuffs
        } else {
            Dispel::Buffs
        }
    }

    pub fn modifier(self, delta: StatDelta) -> dotaoss_core::DeltaModifier {
        Mk::stat_mod(
            self.effect(),
            delta,
            ModFlags::BROKEN.when(self.applies_break),
        )
    }
}

/// Match-scoped Shadow Demon runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x6c)]
pub struct ShadowDemonState {
    pub disruptions: Vec<DisruptionEntry>,
    pub disseminates: Vec<DisseminateLink>,
    pub poison_tracks: Vec<ShadowPoisonTrack>,
    pub purges: Vec<DemonicPurgeEntry>,
}

impl World {
    pub fn can_target_disrupted(&self, ability: Ab, target: Entity) -> bool {
        matches!(ability, Ab::DEMONIC_PURGE | Ab::DEMONIC_CLEANSE)
            && self.stats.get(target).is_some_and(|stats| stats.disrupted)
    }
    pub fn knows_disrupted_target(&self, caster: Entity, ability: Ab, target: Entity) -> bool {
        self.can_target_disrupted(ability, target)
            && self
                .shadow_demon
                .disruptions
                .iter()
                .any(|entry| entry.active && entry.caster == caster && entry.target == target)
    }
}
