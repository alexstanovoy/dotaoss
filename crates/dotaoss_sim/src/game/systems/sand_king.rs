//! Sand King's abilities: Burrowstrike, Sand Storm, Stinger (`sandking_scorpion_strike`),
//! Epicenter, and Caustic Finale (innate).

use dotaoss_core::ItemPotency;
use dotaoss_proto::{Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World};

pub const MAX_SAND_STORMS: usize = 16;
pub const MAX_EPICENTERS: usize = 16;
pub const MAX_SHARD_TIMERS: usize = 16;
pub const MAX_BURROWSTRIKES: usize = 16;
pub const STINGER_ITEM_POTENCY: ItemPotency = ItemPotency::from_percent(60);

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BurrowstrikeTunnel {
    pub caster: Entity,
    pub team: Team,
    pub idx: u8,
    pub caster_pos: Vec2,
    pub front: Vec2,
    pub to: Vec2,
    pub speed: i32,
    pub surface: bool,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BurrowstrikeTrail {
    pub caster: Entity,
    pub team: Team,
    pub from: Vec2,
    pub to: Vec2,
    pub radius: i32,
    pub damage_pct: i32,
    pub stinger_level: u8,
    pub pulse_tick: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ActiveSandStorm {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub dps: i32,
    pub tick_rate: u16,
    pub next_beat_in: u16,
    pub remaining_ticks: u32,
    pub fade_delay: u16,
    pub slow_pct: i16,
    pub blind_pct: i16,
    pub keep_invis_tick: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ActiveEpicenter {
    pub owner: Entity,
    /// Where it goes on once a dead Sand King has left the map.
    pub last_pos: Vec2,
    pub team: Team,
    pub level_idx: u8,
    pub pulses_total: u16,
    pub pulses_done: u16,
    pub total_ticks: u32,
    pub elapsed_ticks: u32,
    pub damage: i32,
    pub base_radius: i32,
    pub radius_inc: i32,
    pub slow_ms: i16,
    pub slow_as: i16,
    pub slow_ticks: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EpicenterShardTimer {
    pub owner: Entity,
    pub next_in: u16,
}

/// Match-scoped Sand King runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x93)]
pub struct SandKingState {
    pub storms: Vec<ActiveSandStorm>,
    pub epicenters: Vec<ActiveEpicenter>,
    pub shard_timers: Vec<EpicenterShardTimer>,
    pub trails: Vec<BurrowstrikeTrail>,
    pub tunnels: Vec<BurrowstrikeTunnel>,
}

impl World {
    /// Whether a Burrowstrike caster has been externally relocated, pushed, banished, or cycloned
    /// away from the spot where the tunnel started.
    pub fn burrowstrike_displaced(&self, unit: Entity, cast_pos: Vec2) -> bool {
        self.pos(unit) != Some(cast_pos)
            || self.has_forced_motion(unit)
            || self.is_out_of_world(unit)
            || self.is_cycloned(unit)
    }

    /// Whether `unit` is currently locked underground during its Burrowstrike travel.
    /// Releases immediately if an external effect relocates, pushes, banishes, or cyclones it.
    pub fn is_burrowing(&self, unit: Entity) -> bool {
        self.sand_king.tunnels.iter().any(|t| {
            t.caster == unit && t.surface && !self.burrowstrike_displaced(unit, t.caster_pos)
        })
    }
}
