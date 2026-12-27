//! Marci (`npc_dota_hero_marci`):
//! - Q — Dispose (`marci_grapple`)
//! - W — Rebound (`marci_companion_run`)
//! - E — Bodyguard (`marci_bodyguard`)
//! - Innate — Special Delivery (`marci_special_delivery`)
//! - R — Unleash (`marci_unleash`)

use dotaoss_proto::Fixed;

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World};

pub const MAX_MARCI_RECORDS: usize = 16;

/// Active Unleash Fury combo tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct UnleashState {
    pub unit: Entity,
    pub level: u8,
    pub charges_left: u8,
    pub last_hit_tick: u32,
    pub cd_until: u32,
    /// The seats, a bit each, whose heroes this Unleash has struck.
    pub struck: u32,
}

/// A single barrier shared by the caster and the guarded ally.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BodyguardBarrier {
    pub caster: Entity,
    pub ally: Entity,
    pub remaining: Fixed,
    pub capacity: Fixed,
    pub replenish_pct: i32,
}

impl crate::game::World {
    /// What a Bodyguard barrier `held` on `entity` still soaks and soaked when it was put on, in
    /// whole points: the one barrier its caster and the guarded ally share, kept in a ledger of
    /// its own. Nothing for any other modifier.
    pub fn shared_barrier_of(
        &self,
        entity: Entity,
        held: &crate::game::Modifier,
    ) -> Option<(i32, i32)> {
        let dotaoss_core::ModifierKind::StatMod {
            effect: dotaoss_proto::EffectId::MARCI_BODYGUARD_BARRIER,
            ..
        } = held.kind
        else {
            return None;
        };
        let shared = self.marci.barriers.iter().find(|shared| {
            Some(shared.caster) == held.source && [shared.caster, shared.ally].contains(&entity)
        })?;
        Some((
            dotaoss_core::Damage::fixed(shared.remaining).ceil(),
            dotaoss_core::Damage::fixed(shared.capacity).ceil(),
        ))
    }
}

impl BodyguardBarrier {
    pub fn absorb(
        barriers: &mut [Self],
        caster: Option<Entity>,
        target: Entity,
        damage: dotaoss_core::Damage,
    ) -> dotaoss_core::Damage {
        let Some(barrier) = barriers.iter_mut().find(|barrier| {
            Some(barrier.caster) == caster && [barrier.caster, barrier.ally].contains(&target)
        }) else {
            return dotaoss_core::Damage::ZERO;
        };
        let soaked = damage.min(dotaoss_core::Damage::fixed(barrier.remaining));
        barrier.remaining -= soaked.health();
        soaked
    }

    pub fn replenish(&mut self, damage: Fixed) {
        self.remaining = (self.remaining + damage.scale_pct(self.replenish_pct)).min(self.capacity);
    }
}

/// Match-scoped Marci runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x35)]
pub struct MarciState {
    pub unleashes: Vec<UnleashState>,
    pub barriers: Vec<BodyguardBarrier>,
}

impl World {
    pub fn unleash_recovering(&self, unit: Entity) -> bool {
        self.marci
            .unleashes
            .iter()
            .any(|state| state.unit == unit && state.cd_until > self.tick)
    }
}
