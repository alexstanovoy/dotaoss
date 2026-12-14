//! World-level deterministic state for Shadow Shaman's Shackles channels and Urnaconda flights.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent Shackles channels across a match (bounded DoS cap).
pub const MAX_SHACKLES: usize = 16;

/// Maximum concurrent Urnaconda projectiles in flight (bounded DoS cap).
pub const MAX_URNACONDAS: usize = 16;

/// Maximum active Serpent Wards per owner (bounded DoS cap).
pub const MAX_SERPENT_WARDS_PER_OWNER: usize = 24;

/// Active channeled Shackles tether between `caster` and `victim`, keyed by cast instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShacklesLink {
    pub caster: Entity,
    pub instance: u32,
    pub victim: Entity,
    pub level: u8,
    pub tick_interval: u16,
    pub next_tick_in: u16,
    pub beats_dealt: u16,
    pub tick_damage: i32,
    pub heal_pct: u16,
    pub scepter_shock_interval: u16,
    pub next_shock_in: u16,
    pub scepter_shock_radius: i32,
    pub scepter_shock_pct: u16,
    pub damage_amp_bp: i32,
}

/// In-flight Aghanim's Shard Urnaconda projectile travelling toward `target_pos`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct UrnacondaFlight {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub speed_per_tick: Fixed,
    pub impact_radius: i32,
    pub impact_damage: i32,
    pub ward_duration: u32,
    pub damage_amp_bp: i32,
    pub ward_level: u8,
}

/// Match-scoped Shadow Shaman runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xc4)]
pub struct ShadowShamanState {
    pub shackles: Vec<ShacklesLink>,
    pub urnacondas: Vec<UrnacondaFlight>,
}

impl ShadowShamanState {
    pub fn is_idle(&self) -> bool {
        let Self {
            shackles,
            urnacondas,
        } = self;
        shackles.is_empty() && urnacondas.is_empty()
    }
}
