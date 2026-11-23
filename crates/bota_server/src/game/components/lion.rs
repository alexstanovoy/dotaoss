use bota_proto::{SlotId, Vec2};

use crate::engine::state_hash;
use crate::game::Entity;

/// An Earth Spike wave travelling along the ground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EarthSpike {
    pub owner: Entity,
    pub origin: Vec2,
    pub end: Vec2,
    pub traveled: i32,
    pub max_distance: i32,
    pub speed: i32,
    pub width: i32,
    pub cone: bool,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub struck: Vec<Entity>,
}

state_hash!(EarthSpike {
    owner,
    origin,
    end,
    traveled,
    max_distance,
    speed,
    width,
    cone,
    damage,
    damage_amp_bp,
    stun_ticks,
    struck
});

/// Active Mana Drain channel state on Lion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManaDrainState {
    pub targets: Vec<Entity>,
    pub ally: bool,
    pub level: u8,
    pub break_distance: i32,
    pub mana_per_sec: i32,
    pub slow_pct: i32,
    pub ticks_elapsed: u32,
    pub max_ticks: u32,
}

state_hash!(ManaDrainState {
    targets,
    ally,
    level,
    break_distance,
    mana_per_sec,
    slow_pct,
    ticks_elapsed,
    max_ticks
});

/// Enemy hero seats killed or assisted by Lion that are currently dead (for To Hell).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToHellVictims {
    pub dead_seats: Vec<SlotId>,
}

state_hash!(ToHellVictims { dead_seats });
