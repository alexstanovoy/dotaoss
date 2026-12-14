//! World-level deterministic state for Tusk's Ice Shards projectiles, Snowball flights, and
//! Tag Team active auras. Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Bounded cap on concurrent Ice Shards projectiles in flight.
pub const MAX_ICE_SHARDS: usize = 16;

/// Bounded cap on concurrent Snowballs active.
pub const MAX_SNOWBALLS: usize = 10;

/// Bounded cap on passengers inside a single Snowball.
pub const MAX_SNOWBALL_PASSENGERS: usize = 8;

/// Bounded cap on active Tag Team auras.
pub const MAX_TAG_TEAMS: usize = 10;

/// In-flight Ice Shards projectile that forms a semicircular ice wall at `target_pos`.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct IceShardsFlight {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub dir: Vec2,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub wall_duration: u32,
    pub shard_count: u8,
    pub shard_distance: i32,
    pub shard_angle_step: i32,
    pub dps_damage: i32,
    pub dps_slow_pct: i16,
    pub hit: Vec<Entity>,
}

/// Active Snowball (windup or rolling) carrying Tusk and allied hero passengers.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SnowballFlight {
    pub owner: Entity,
    pub team: Team,
    pub target: Entity,
    pub last_target_pos: Vec2,
    pub pos: Vec2,
    pub windup_left: u16,
    pub roll_left: u16,
    pub launched: bool,
    pub base_speed: i32,
    pub speed_bonus: i32,
    pub base_damage: i32,
    pub damage_bonus: i32,
    pub damage_amp_bp: i32,
    pub base_stun_ticks: u32,
    pub stun_bonus_ticks: u32,
    pub radius: i32,
    pub grow_rate_per_sec: i32,
    pub grab_radius: i32,
    pub rolled_ticks: u16,
    pub reflected: bool,
    pub passengers: Vec<Entity>,
    pub hit: Vec<Entity>,
}

/// Active Tag Team aura on a caster.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TagTeamAura {
    pub owner: Entity,
    pub team: Team,
    pub remaining_ticks: u32,
    pub radius: i32,
    pub bonus_damage: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
}

/// Match-scoped Tusk runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xf2)]
pub struct TuskState {
    pub ice_shards: Vec<IceShardsFlight>,
    pub snowballs: Vec<SnowballFlight>,
    pub tag_teams: Vec<TagTeamAura>,
}

impl TuskState {
    pub fn is_idle(&self) -> bool {
        let Self {
            ice_shards,
            snowballs,
            tag_teams,
        } = self;
        ice_shards.is_empty() && snowballs.is_empty() && tag_teams.is_empty()
    }
}
