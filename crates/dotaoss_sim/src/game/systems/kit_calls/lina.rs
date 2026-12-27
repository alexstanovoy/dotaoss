//! Generated `KitCalls` table and forwarders for `lina`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_dragon_slave: fn(&mut World, CastCx) -> CastResult,
    pub cast_flame_cloak: fn(&mut World, CastCx) -> CastResult,
    pub cast_laguna_blade: fn(&mut World, CastCx) -> CastResult,
    pub cast_light_strike_array: fn(&mut World, CastCx) -> CastResult,
    pub on_damage_lina: fn(&mut World, &[Landed]),
    pub teardown_lina: fn(&mut World, Entity, bool),
    pub tick_lina: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_dragon_slave(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lina.cast_dragon_slave)(self, a0)
    }
    #[inline]
    pub fn cast_flame_cloak(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lina.cast_flame_cloak)(self, a0)
    }
    #[inline]
    pub fn cast_laguna_blade(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lina.cast_laguna_blade)(self, a0)
    }
    #[inline]
    pub fn cast_light_strike_array(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lina.cast_light_strike_array)(self, a0)
    }
    #[inline]
    pub fn on_damage_lina(&mut self, a0: &[Landed]) {
        (self.kits.lina.on_damage_lina)(self, a0)
    }
    #[inline]
    pub fn teardown_lina(&mut self, a0: Entity, a1: bool) {
        (self.kits.lina.teardown_lina)(self, a0, a1)
    }
    #[inline]
    pub fn tick_lina(&mut self) {
        (self.kits.lina.tick_lina)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_dragon_slave: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lina::cast_dragon_slave` invoked with stub KitCalls")
    },
    cast_flame_cloak: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lina::cast_flame_cloak` invoked with stub KitCalls")
    },
    cast_laguna_blade: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lina::cast_laguna_blade` invoked with stub KitCalls")
    },
    cast_light_strike_array: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lina::cast_light_strike_array` invoked with stub KitCalls")
    },
    on_damage_lina: |_: &mut World, _: &[Landed]| {
        panic!("kit call `lina::on_damage_lina` invoked with stub KitCalls")
    },
    teardown_lina: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `lina::teardown_lina` invoked with stub KitCalls")
    },
    tick_lina: |_: &mut World| panic!("kit call `lina::tick_lina` invoked with stub KitCalls"),
};
