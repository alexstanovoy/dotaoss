//! World-level deterministic state for Leshrac's Split Earth pulses, Diabolic Edict salvos,
//! Lightning Storm chain jumps, and Pulse Nova active toggles.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

pub const MAX_SPLIT_EARTHS: usize = 32;
pub const MAX_EDICTS: usize = 16;
pub const MAX_LIGHTNING_CHAINS: usize = 32;
pub const MAX_PULSE_NOVAS: usize = 16;

/// Delayed Split Earth detonation (and Aghanim's Shard expanding repeat pulses).
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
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

/// Active Diabolic Edict periodic random explosions around the caster (persists at death position).
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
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

/// Active Lightning Storm chain jumping between nearby enemies.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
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

/// Active Pulse Nova toggle timer (and L25 periodic Lightning Storm strike timer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PulseNovaState {
    pub owner: Entity,
    pub level: u8,
    pub next_pulse_tick: u32,
    pub next_lightning_tick: u32,
}

/// Per-world Leshrac runtime state. Empty by default, contributing zero bytes to `StateHash`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xfc)]
pub struct LeshracState {
    pub split_earths: Vec<SplitEarthPulse>,
    pub edicts: Vec<DiabolicEdict>,
    pub chains: Vec<LightningStormChain>,
    pub pulse_novas: Vec<PulseNovaState>,
}

impl LeshracState {
    pub fn is_empty(&self) -> bool {
        self.is_idle()
    }

    pub fn is_idle(&self) -> bool {
        let Self {
            split_earths,
            edicts,
            chains,
            pulse_novas,
        } = self;
        split_earths.is_empty() && edicts.is_empty() && chains.is_empty() && pulse_novas.is_empty()
    }
}
