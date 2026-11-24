//! World-level deterministic state for Lina's delayed Light Strike Array and Laguna Blade.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent pending Light Strike Array strikes (bounded DoS cap).
pub const MAX_PENDING_LSA: usize = 16;

/// Maximum concurrent pending Laguna Blade strikes (bounded DoS cap).
pub const MAX_PENDING_LAGUNA: usize = 16;

/// Delayed Light Strike Array detonation waiting for its `fire_tick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingLsa {
    pub caster: Entity,
    pub team: Team,
    pub level: u8,
    pub center: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub stun_ticks: u32,
    pub damage_amp_bp: i32,
    pub fire_tick: u32,
}

state_hash!(PendingLsa {
    caster,
    team,
    level,
    center,
    radius,
    damage,
    stun_ticks,
    damage_amp_bp,
    fire_tick
});

/// Delayed Laguna Blade impact waiting for its `fire_tick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingLaguna {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub fire_tick: u32,
}

state_hash!(PendingLaguna {
    caster,
    target,
    level,
    damage,
    damage_amp_bp,
    fire_tick
});

/// World-level deterministic runtime state for Lina.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinaState {
    pub pending_lsa: Vec<PendingLsa>,
    pub pending_laguna: Vec<PendingLaguna>,
}

impl StateHash for LinaState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.pending_lsa.is_empty() && self.pending_laguna.is_empty() {
            return;
        }
        fnv.u8(0xc6);
        self.pending_lsa.state_hash(fnv);
        self.pending_laguna.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for LinaState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            pending_lsa: vec![PendingLsa {
                caster: Entity::low(),
                team: Team::Radiant,
                level: 3,
                center: Vec2::ZERO,
                radius: 250,
                damage: 215,
                stun_ticks: 72,
                damage_amp_bp: 10_000,
                fire_tick: 15,
            }],
            pending_laguna: vec![PendingLaguna {
                caster: Entity::low(),
                target: Entity::high(),
                level: 2,
                damage: 690,
                damage_amp_bp: 10_000,
                fire_tick: 8,
            }],
        }
    }
}
