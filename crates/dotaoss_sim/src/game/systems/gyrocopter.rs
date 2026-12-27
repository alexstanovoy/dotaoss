//! Gyrocopter's abilities: Rocket Barrage, Homing Missile (+Shard), Flak Cannon,
//! Call Down, Side Gunner (Scepter), and innate Afterburner.

use dotaoss_proto::{AbilityId as Ab, Vec2};

use crate::engine::Entity;
use crate::game::World;

pub const MAX_AFTERBURNER: usize = 256;
pub const MISSILE_HIT_RAD: i32 = 32;
pub const MISSILE_VIS_RAD: i32 = 400;

#[inline]
pub fn dist_sq(a: Vec2, b: Vec2) -> i64 {
    let dx = i64::from(a.x.raw) - i64::from(b.x.raw);
    let dy = i64::from(a.y.raw) - i64::from(b.y.raw);
    dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
}

impl World {
    pub fn gmod(
        &mut self,
        on: Entity,
        mk: impl crate::game::AbilityModifier,
        src: Entity,
        ab: Ab,
        dur: Option<u32>,
    ) {
        self.apply_ability_mod(on, mk, Some(src), ab, dur);
    }
}
