//! World-level deterministic state for Leshrac's Split Earth pulses, Diabolic Edict salvos,
//! Lightning Storm chain jumps, and Pulse Nova active toggles.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

pub const MAX_SPLIT_EARTHS: usize = 32;
pub const MAX_EDICTS: usize = 16;
pub const MAX_LIGHTNING_CHAINS: usize = 32;
pub const MAX_PULSE_NOVAS: usize = 16;

/// Delayed Split Earth detonation (and Aghanim's Shard expanding repeat pulses).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitEarthPulse {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub delay_left: u32,
    pub repeats_left: u8,
    pub repeat_delay: u32,
    pub radius_increase: i32,
}

state_hash!(SplitEarthPulse {
    owner,
    team,
    center,
    radius,
    damage,
    damage_amp_bp,
    stun_ticks,
    delay_left,
    repeats_left,
    repeat_delay,
    radius_increase
});

/// Active Diabolic Edict periodic random explosions around the caster (persists at death position).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiabolicEdict {
    pub owner: Entity,
    pub team: Team,
    pub last_pos: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub targets: u8,
    pub num_explosions: u16,
    pub total_ticks: u32,
    pub elapsed: u32,
    pub fired: u16,
}

state_hash!(DiabolicEdict {
    owner,
    team,
    last_pos,
    radius,
    damage,
    damage_amp_bp,
    targets,
    num_explosions,
    total_ticks,
    elapsed,
    fired
});

/// Active Lightning Storm chain jumping between nearby enemies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightningStormChain {
    pub owner: Entity,
    pub team: Team,
    pub at: Vec2,
    pub struck: Vec<Entity>,
    pub jumps_left: u8,
    pub radius: i32,
    pub jump_delay: u32,
    pub wait: u32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
}

state_hash!(LightningStormChain {
    owner,
    team,
    at,
    struck,
    jumps_left,
    radius,
    jump_delay,
    wait,
    damage,
    damage_amp_bp,
    slow_pct,
    slow_ticks
});

/// Active Pulse Nova toggle timer (and L25 periodic Lightning Storm strike timer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PulseNovaState {
    pub owner: Entity,
    pub level: u8,
    pub next_pulse_tick: u32,
    pub next_lightning_tick: u32,
}

state_hash!(PulseNovaState {
    owner,
    level,
    next_pulse_tick,
    next_lightning_tick
});

/// Per-world Leshrac runtime state. Empty by default, contributing zero bytes to `StateHash`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeshracState {
    pub split_earths: Vec<SplitEarthPulse>,
    pub edicts: Vec<DiabolicEdict>,
    pub chains: Vec<LightningStormChain>,
    pub pulse_novas: Vec<PulseNovaState>,
}

impl LeshracState {
    pub fn is_empty(&self) -> bool {
        self.split_earths.is_empty()
            && self.edicts.is_empty()
            && self.chains.is_empty()
            && self.pulse_novas.is_empty()
    }
}

impl StateHash for LeshracState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.is_empty() {
            return;
        }
        fnv.u8(0xfc);
        self.split_earths.state_hash(fnv);
        self.edicts.state_hash(fnv);
        self.chains.state_hash(fnv);
        self.pulse_novas.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for LeshracState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            split_earths: vec![SplitEarthPulse {
                owner: Entity::low(),
                team: Team::Radiant,
                center: Vec2::ZERO,
                radius: 210,
                damage: 280,
                damage_amp_bp: 10_000,
                stun_ticks: 48,
                delay_left: 11,
                repeats_left: 2,
                repeat_delay: 150,
                radius_increase: 45,
            }],
            edicts: vec![DiabolicEdict {
                owner: Entity::low(),
                team: Team::Radiant,
                last_pos: Vec2::ZERO,
                radius: 450,
                damage: 30,
                damage_amp_bp: 10_000,
                targets: 2,
                num_explosions: 50,
                total_ticks: 240,
                elapsed: 10,
                fired: 2,
            }],
            chains: vec![LightningStormChain {
                owner: Entity::low(),
                team: Team::Radiant,
                at: Vec2::ZERO,
                struck: vec![Entity::high()],
                jumps_left: 5,
                radius: 450,
                jump_delay: 8,
                wait: 4,
                damage: 240,
                damage_amp_bp: 10_000,
                slow_pct: 75,
                slow_ticks: 36,
            }],
            pulse_novas: vec![PulseNovaState {
                owner: Entity::low(),
                level: 2,
                next_pulse_tick: 30,
                next_lightning_tick: 60,
            }],
        }
    }
}
