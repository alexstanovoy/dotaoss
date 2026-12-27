//! Generated `KitCalls` table and forwarders for `storm_spirit`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::AbilityId;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_ball_lightning: fn(&mut World, CastCx) -> CastResult,
    pub cast_electric_vortex: fn(&mut World, CastCx) -> CastResult,
    pub cast_overload_shard: fn(&mut World, CastCx) -> CastResult,
    pub cast_static_remnant: fn(&mut World, CastCx) -> CastResult,
    pub on_ability_cast_overload: fn(&mut World, Entity, AbilityId),
    pub on_attack_landed_overload: fn(&mut World, &Landed),
    pub on_hero_death_storm_spirit: fn(&mut World, &crate::game::FallenBody, Option<Entity>, u16),
    pub on_level_up_galvanized: fn(&mut World, Entity, u8),
    pub teardown_storm_spirit: fn(&mut World, Entity, bool),
    pub tick_storm_spirit: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_ball_lightning(&mut self, a0: CastCx) -> CastResult {
        (self.kits.storm_spirit.cast_ball_lightning)(self, a0)
    }
    #[inline]
    pub fn cast_electric_vortex(&mut self, a0: CastCx) -> CastResult {
        (self.kits.storm_spirit.cast_electric_vortex)(self, a0)
    }
    #[inline]
    pub fn cast_overload_shard(&mut self, a0: CastCx) -> CastResult {
        (self.kits.storm_spirit.cast_overload_shard)(self, a0)
    }
    #[inline]
    pub fn cast_static_remnant(&mut self, a0: CastCx) -> CastResult {
        (self.kits.storm_spirit.cast_static_remnant)(self, a0)
    }
    #[inline]
    pub fn on_ability_cast_overload(&mut self, a0: Entity, a1: AbilityId) {
        (self.kits.storm_spirit.on_ability_cast_overload)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_overload(&mut self, a0: &Landed) {
        (self.kits.storm_spirit.on_attack_landed_overload)(self, a0)
    }
    #[inline]
    pub fn on_hero_death_storm_spirit(
        &mut self,
        a0: &crate::game::FallenBody,
        a1: Option<Entity>,
        a2: u16,
    ) {
        (self.kits.storm_spirit.on_hero_death_storm_spirit)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_level_up_galvanized(&mut self, a0: Entity, a1: u8) {
        (self.kits.storm_spirit.on_level_up_galvanized)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_storm_spirit(&mut self, a0: Entity, a1: bool) {
        (self.kits.storm_spirit.teardown_storm_spirit)(self, a0, a1)
    }
    #[inline]
    pub fn tick_storm_spirit(&mut self) {
        (self.kits.storm_spirit.tick_storm_spirit)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_ball_lightning: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `storm_spirit::cast_ball_lightning` invoked with stub KitCalls")
    },
    cast_electric_vortex: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `storm_spirit::cast_electric_vortex` invoked with stub KitCalls")
    },
    cast_overload_shard: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `storm_spirit::cast_overload_shard` invoked with stub KitCalls")
    },
    cast_static_remnant: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `storm_spirit::cast_static_remnant` invoked with stub KitCalls")
    },
    on_ability_cast_overload: |_: &mut World, _: Entity, _: AbilityId| {
        panic!("kit call `storm_spirit::on_ability_cast_overload` invoked with stub KitCalls")
    },
    on_attack_landed_overload: |_: &mut World, _: &Landed| {
        panic!("kit call `storm_spirit::on_attack_landed_overload` invoked with stub KitCalls")
    },
    on_hero_death_storm_spirit: |_: &mut World,
                                 _: &crate::game::FallenBody,
                                 _: Option<Entity>,
                                 _: u16| {
        panic!("kit call `storm_spirit::on_hero_death_storm_spirit` invoked with stub KitCalls")
    },
    on_level_up_galvanized: |_: &mut World, _: Entity, _: u8| {
        panic!("kit call `storm_spirit::on_level_up_galvanized` invoked with stub KitCalls")
    },
    teardown_storm_spirit: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `storm_spirit::teardown_storm_spirit` invoked with stub KitCalls")
    },
    tick_storm_spirit: |_: &mut World| {
        panic!("kit call `storm_spirit::tick_storm_spirit` invoked with stub KitCalls")
    },
};
