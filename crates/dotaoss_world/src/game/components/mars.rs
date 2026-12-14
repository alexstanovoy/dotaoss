//! World-level deterministic state for Mars's Spear of Mars projectiles and Arena of Blood walls.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent Spear of Mars projectiles in flight (bounded DoS cap).
pub const MAX_MARS_SPEARS: usize = 16;

/// Maximum active Arena of Blood instances per owner (bounded DoS cap).
pub const MAX_ARENAS_PER_OWNER: usize = 2;

/// Maximum active Arena of Blood instances across a match (bounded DoS cap).
pub const MAX_ARENAS: usize = 16;

/// In-flight Spear of Mars linear projectile capable of skewering enemy heroes onto obstacles.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MarsSpear {
    pub owner: Entity,
    pub body: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub vision_radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub knockback_dist: i32,
    pub knockback_ticks: u32,
    pub max_impale: u8,
    pub skewered: Vec<Entity>,
    pub hit: Vec<Entity>,
    pub shard_trail: bool,
    pub shard_trail_ticks: u32,
    pub shard_trail_radius: i32,
    pub shard_dps: i32,
    pub shard_slow_pct: i16,
    pub shard_linger_ticks: u32,
    pub shard_interval: u16,
    pub trail_accum: Fixed,
    pub launch_tier: u8,
}

/// Per-victim cooldown entry for Arena of Blood wall spear attacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ArenaSpearCooldown {
    pub victim: Entity,
    pub ready_tick: u32,
}

/// Active Arena of Blood circular barrier wall.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ArenaOfBlood {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: Fixed,
    pub formation_left: u16,
    pub remaining_ticks: u32,
    pub spear_damage: i32,
    pub spear_amp_bp: i32,
    pub spear_wall_dist: Fixed,
    pub spear_interval: u16,
    pub health_regen_tenths: i16,
    pub scepter: bool,
    pub kill_buff_ticks: u32,
    pub kill_buff_dmg_pct: i16,
    pub kill_buff_heal_pct: i16,
    pub trapped: Vec<Entity>,
    pub spear_cooldowns: Vec<ArenaSpearCooldown>,
}

/// Match-scoped Mars runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xc5)]
pub struct MarsState {
    pub spears: Vec<MarsSpear>,
    pub arenas: Vec<ArenaOfBlood>,
}

impl MarsState {
    pub fn is_idle(&self) -> bool {
        let Self { spears, arenas } = self;
        spears.is_empty() && arenas.is_empty()
    }
}
