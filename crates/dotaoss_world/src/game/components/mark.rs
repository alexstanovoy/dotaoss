use dotaoss_proto::{AbilityId, Fixed, Vec2};

use crate::engine::Entity;
use crate::engine::{Specimen, StateHash};

/// Something an ability leaves in the world to be seen: a burst where a
/// raze landed, the rot about its caster, a hold on what a dismember eats,
/// a link of a hook's chain. It takes no room and does nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Mark {
    pub ability: AbilityId,
    pub owner: Entity,
}

/// A boulder released toward a fixed impact point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BoulderFlight {
    pub origin: Vec2,
    pub aim: Vec2,
    pub launched: u32,
    pub ticks: u32,
    pub level: u8,
}

/// Shockwave's travelled distance and the units it has already crossed.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Shockwave {
    pub aim: Vec2,
    pub distance: Fixed,
    pub speed: Fixed,
    pub travelled: Fixed,
    pub start_radius: Fixed,
    pub end_radius: Fixed,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub struck: Vec<Entity>,
}
