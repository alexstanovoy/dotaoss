//! Generated `KitCalls` table and forwarders for `earth_spirit`.

use crate::engine::Entity;
use crate::game::systems::earth_spirit::EarthSpiritUnit;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::{AbilityId, Target, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_boulder_smash: fn(&mut World, CastCx) -> CastResult,
    pub cast_geomagnetic_grip: fn(&mut World, CastCx) -> CastResult,
    pub cast_magnetize: fn(&mut World, CastCx) -> CastResult,
    pub cast_petrify: fn(&mut World, CastCx) -> CastResult,
    pub cast_rolling_boulder: fn(&mut World, CastCx) -> CastResult,
    pub cast_stone_caller: fn(&mut World, CastCx) -> CastResult,
    pub earth_spirit_cast_range: fn(&World, Entity, AbilityId, usize, Target) -> Option<i32>,
    pub earth_spirit_petrified: fn(&World, Entity) -> bool,
    pub earth_spirit_unit: fn(&World, Entity, AbilityId, Entity) -> Option<EarthSpiritUnit>,
    pub earth_spirit_unit_in_reach:
        fn(&World, Entity, AbilityId, usize, Entity) -> Option<EarthSpiritUnit>,
    pub finish_magnetize: fn(&mut World, Entity, Entity, bool),
    pub finish_petrify: fn(&mut World, Entity, bool),
    pub nearby_enchant_stone: fn(&World, Entity, Vec2) -> Option<usize>,
    pub teardown_earth_spirit: fn(&mut World, Entity, bool),
    pub tick_earth_spirit: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_boulder_smash(&mut self, a0: CastCx) -> CastResult {
        (self.kits.earth_spirit.cast_boulder_smash)(self, a0)
    }
    #[inline]
    pub fn cast_geomagnetic_grip(&mut self, a0: CastCx) -> CastResult {
        (self.kits.earth_spirit.cast_geomagnetic_grip)(self, a0)
    }
    #[inline]
    pub fn cast_magnetize(&mut self, a0: CastCx) -> CastResult {
        (self.kits.earth_spirit.cast_magnetize)(self, a0)
    }
    #[inline]
    pub fn cast_petrify(&mut self, a0: CastCx) -> CastResult {
        (self.kits.earth_spirit.cast_petrify)(self, a0)
    }
    #[inline]
    pub fn cast_rolling_boulder(&mut self, a0: CastCx) -> CastResult {
        (self.kits.earth_spirit.cast_rolling_boulder)(self, a0)
    }
    #[inline]
    pub fn cast_stone_caller(&mut self, a0: CastCx) -> CastResult {
        (self.kits.earth_spirit.cast_stone_caller)(self, a0)
    }
    #[inline]
    pub fn earth_spirit_cast_range(
        &self,
        a0: Entity,
        a1: AbilityId,
        a2: usize,
        a3: Target,
    ) -> Option<i32> {
        (self.kits.earth_spirit.earth_spirit_cast_range)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn earth_spirit_petrified(&self, a0: Entity) -> bool {
        (self.kits.earth_spirit.earth_spirit_petrified)(self, a0)
    }
    #[inline]
    pub fn earth_spirit_unit(
        &self,
        a0: Entity,
        a1: AbilityId,
        a2: Entity,
    ) -> Option<EarthSpiritUnit> {
        (self.kits.earth_spirit.earth_spirit_unit)(self, a0, a1, a2)
    }
    #[inline]
    pub fn earth_spirit_unit_in_reach(
        &self,
        a0: Entity,
        a1: AbilityId,
        a2: usize,
        a3: Entity,
    ) -> Option<EarthSpiritUnit> {
        (self.kits.earth_spirit.earth_spirit_unit_in_reach)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn finish_magnetize(&mut self, a0: Entity, a1: Entity, a2: bool) {
        (self.kits.earth_spirit.finish_magnetize)(self, a0, a1, a2)
    }
    #[inline]
    pub fn finish_petrify(&mut self, a0: Entity, a1: bool) {
        (self.kits.earth_spirit.finish_petrify)(self, a0, a1)
    }
    #[inline]
    pub fn nearby_enchant_stone(&self, a0: Entity, a1: Vec2) -> Option<usize> {
        (self.kits.earth_spirit.nearby_enchant_stone)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_earth_spirit(&mut self, a0: Entity, a1: bool) {
        (self.kits.earth_spirit.teardown_earth_spirit)(self, a0, a1)
    }
    #[inline]
    pub fn tick_earth_spirit(&mut self) {
        (self.kits.earth_spirit.tick_earth_spirit)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_boulder_smash: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `earth_spirit::cast_boulder_smash` invoked with stub KitCalls")
    },
    cast_geomagnetic_grip: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `earth_spirit::cast_geomagnetic_grip` invoked with stub KitCalls")
    },
    cast_magnetize: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `earth_spirit::cast_magnetize` invoked with stub KitCalls")
    },
    cast_petrify: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `earth_spirit::cast_petrify` invoked with stub KitCalls")
    },
    cast_rolling_boulder: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `earth_spirit::cast_rolling_boulder` invoked with stub KitCalls")
    },
    cast_stone_caller: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `earth_spirit::cast_stone_caller` invoked with stub KitCalls")
    },
    earth_spirit_cast_range: |_: &World,
                              _: Entity,
                              _: AbilityId,
                              _: usize,
                              _: Target|
     -> Option<i32> {
        panic!("kit call `earth_spirit::earth_spirit_cast_range` invoked with stub KitCalls")
    },
    earth_spirit_petrified: |_: &World, _: Entity| -> bool {
        panic!("kit call `earth_spirit::earth_spirit_petrified` invoked with stub KitCalls")
    },
    earth_spirit_unit: |_: &World, _: Entity, _: AbilityId, _: Entity| -> Option<EarthSpiritUnit> {
        panic!("kit call `earth_spirit::earth_spirit_unit` invoked with stub KitCalls")
    },
    earth_spirit_unit_in_reach: |_: &World,
                                 _: Entity,
                                 _: AbilityId,
                                 _: usize,
                                 _: Entity|
     -> Option<EarthSpiritUnit> {
        panic!("kit call `earth_spirit::earth_spirit_unit_in_reach` invoked with stub KitCalls")
    },
    finish_magnetize: |_: &mut World, _: Entity, _: Entity, _: bool| {
        panic!("kit call `earth_spirit::finish_magnetize` invoked with stub KitCalls")
    },
    finish_petrify: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `earth_spirit::finish_petrify` invoked with stub KitCalls")
    },
    nearby_enchant_stone: |_: &World, _: Entity, _: Vec2| -> Option<usize> {
        panic!("kit call `earth_spirit::nearby_enchant_stone` invoked with stub KitCalls")
    },
    teardown_earth_spirit: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `earth_spirit::teardown_earth_spirit` invoked with stub KitCalls")
    },
    tick_earth_spirit: |_: &mut World| {
        panic!("kit call `earth_spirit::tick_earth_spirit` invoked with stub KitCalls")
    },
};
