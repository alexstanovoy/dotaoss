use bota_proto::Vec2;

use crate::engine::state_hash;
use crate::game::Entity;

/// A Storm Hammer in flight towards its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StormBolt {
    pub owner: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub speed: i32,
    pub damage: i32,
    pub stun_ticks: u32,
    pub aoe: i32,
    pub damage_amp_bp: i32,
    pub scepter: bool,
    pub carrying_sven: bool,
}

state_hash!(StormBolt {
    owner,
    target,
    last_pos,
    speed,
    damage,
    stun_ticks,
    aoe,
    damage_amp_bp,
    scepter,
    carrying_sven
});
