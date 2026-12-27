//! Spirit Breaker's abilities: Charge of Darkness, Bulldoze, Greater Bash,
//! Planar Pocket (Aghanim's Shard), Empowering Haste (`spirit_breaker_bull_rush` innate),
//! and Nether Strike.

use dotaoss_proto::EffectId;

use crate::game::{Entity, World};

pub const GREATER_BASH_PRD_PLACE: usize = 14;
pub const CHARGE_ARRIVAL_RADIUS: i32 = 150;
pub const CHARGE_RETARGET_RADIUS: i32 = 4_000;
pub const NETHER_STRIKE_OFFSET: i32 = 64;

impl World {
    pub fn is_charging_of_darkness(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::CHARGE_OF_DARKNESS)
    }
}
