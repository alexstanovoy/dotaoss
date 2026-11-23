use bota_proto::{Team, Vec2};

use crate::engine::state_hash;
use crate::game::Entity;

/// A Shadow Strike poisoned dagger flying towards its target (homing, disjointable).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QopDagger {
    pub owner: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub speed: i32,
    pub initial_damage: i32,
    pub dot_damage: i32,
    pub slow_pct: u8,
    pub duration_ticks: u32,
    pub interval_ticks: u16,
    pub damage_amp_bp: i32,
    pub primary: bool,
    pub scepter_scream: bool,
    pub source_team: Team,
}

state_hash!(QopDagger {
    owner,
    target,
    last_pos,
    speed,
    initial_damage,
    dot_damage,
    slow_pct,
    duration_ticks,
    interval_ticks,
    damage_amp_bp,
    primary,
    scepter_scream,
    source_team
});

/// A Scream of Pain projectile flying towards its target (homing, non-disjointable).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreamBolt {
    pub owner: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub speed: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub reflect_to_self: bool,
}

state_hash!(ScreamBolt {
    owner,
    target,
    last_pos,
    speed,
    damage,
    damage_amp_bp,
    reflect_to_self
});

/// A Sonic Wave expanding cone travelling along the ground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SonicWave {
    pub owner: Entity,
    pub origin: Vec2,
    pub dir_x_milli: i32,
    pub dir_y_milli: i32,
    pub traveled: i32,
    pub max_distance: i32,
    pub speed: i32,
    pub starting_aoe: i32,
    pub final_aoe: i32,
    pub total_damage: i32,
    pub damage_amp_bp: i32,
    pub knockback_distance: i32,
    pub knockback_ticks: u16,
    pub tick_rate_ticks: u16,
    pub struck: Vec<Entity>,
}

state_hash!(SonicWave {
    owner,
    origin,
    dir_x_milli,
    dir_y_milli,
    traveled,
    max_distance,
    speed,
    starting_aoe,
    final_aoe,
    total_damage,
    damage_amp_bp,
    knockback_distance,
    knockback_ticks,
    tick_rate_ticks,
    struck
});
