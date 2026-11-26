//! World-level deterministic state for Bloodseeker's Blood Rite delays, Rupture movement
//! trackers, and Thirst kill-linger timers. Contributes zero bytes to `World`'s state hash
//! when empty.

use bota_proto::{Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent pending Blood Rite circles across a match (bounded DoS cap).
pub const MAX_BLOOD_RITES: usize = 16;

/// Maximum concurrent Rupture movement trackers across a match (bounded DoS cap).
pub const MAX_RUPTURES: usize = 16;

/// Maximum concurrent Thirst post-kill linger entries across a match (bounded DoS cap).
pub const MAX_THIRST_LINGERS: usize = 32;

/// Pending Blood Rite ground circle awaiting its 2.6s detonation delay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BloodRite {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub silence_ticks: u32,
    pub damage_amp_bp: i32,
    pub remaining_ticks: u32,
}

state_hash!(BloodRite {
    owner,
    team,
    center,
    radius,
    damage,
    silence_ticks,
    damage_amp_bp,
    remaining_ticks
});

/// Active Rupture movement tracker for a single ruptured target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuptureTrack {
    pub caster: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub move_dmg_pct: u16,
    pub damage_amp_bp: i32,
    pub accum_milli: i32,
    pub beat_in: u8,
}

state_hash!(RuptureTrack {
    caster,
    target,
    last_pos,
    move_dmg_pct,
    damage_amp_bp,
    accum_milli,
    beat_in
});

/// Lingering Thirst movement speed bonus after an enemy hero dies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThirstLinger {
    pub owner: Entity,
    pub bonus_pct: u16,
    pub remaining_ticks: u32,
}

state_hash!(ThirstLinger {
    owner,
    bonus_pct,
    remaining_ticks
});

/// Match-scoped Bloodseeker runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BloodseekerState {
    pub rites: Vec<BloodRite>,
    pub ruptures: Vec<RuptureTrack>,
    pub thirst_lingers: Vec<ThirstLinger>,
}

impl StateHash for BloodseekerState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.rites.is_empty() && self.ruptures.is_empty() && self.thirst_lingers.is_empty() {
            return;
        }
        fnv.u8(0xfa);
        self.rites.state_hash(fnv);
        self.ruptures.state_hash(fnv);
        self.thirst_lingers.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for BloodseekerState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            rites: vec![BloodRite {
                owner: Entity::low(),
                team: Team::Radiant,
                center: Vec2::ZERO,
                radius: 600,
                damage: 265,
                silence_ticks: 180,
                damage_amp_bp: 10_000,
                remaining_ticks: 78,
            }],
            ruptures: vec![RuptureTrack {
                caster: Entity::low(),
                target: Entity::high(),
                last_pos: Vec2::ZERO,
                move_dmg_pct: 55,
                damage_amp_bp: 10_000,
                accum_milli: 500,
                beat_in: 4,
            }],
            thirst_lingers: vec![ThirstLinger {
                owner: Entity::low(),
                bonus_pct: 36,
                remaining_ticks: 120,
            }],
        }
    }
}
