//! Generated `KitCalls` table and forwarders for `brewlings`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_cinder_dash: fn(&mut World, CastCx) -> CastResult,
    pub cast_dispel_magic: fn(&mut World, CastCx) -> CastResult,
    pub cast_hurl_boulder: fn(&mut World, CastCx) -> CastResult,
    pub cast_primal_split_cancel: fn(&mut World, CastCx) -> CastResult,
    pub cast_storm_cyclone: fn(&mut World, CastCx) -> CastResult,
    pub cast_wind_walk: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_brewling: fn(&mut World, Entity, Entity),
    pub teardown_brewmaster: fn(&mut World, Entity),
    pub tick_brewmaster: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_cinder_dash(&mut self, a0: CastCx) -> CastResult {
        (self.kits.brewlings.cast_cinder_dash)(self, a0)
    }
    #[inline]
    pub fn cast_dispel_magic(&mut self, a0: CastCx) -> CastResult {
        (self.kits.brewlings.cast_dispel_magic)(self, a0)
    }
    #[inline]
    pub fn cast_hurl_boulder(&mut self, a0: CastCx) -> CastResult {
        (self.kits.brewlings.cast_hurl_boulder)(self, a0)
    }
    #[inline]
    pub fn cast_primal_split_cancel(&mut self, a0: CastCx) -> CastResult {
        (self.kits.brewlings.cast_primal_split_cancel)(self, a0)
    }
    #[inline]
    pub fn cast_storm_cyclone(&mut self, a0: CastCx) -> CastResult {
        (self.kits.brewlings.cast_storm_cyclone)(self, a0)
    }
    #[inline]
    pub fn cast_wind_walk(&mut self, a0: CastCx) -> CastResult {
        (self.kits.brewlings.cast_wind_walk)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_brewling(&mut self, a0: Entity, a1: Entity) {
        (self.kits.brewlings.on_attack_landed_brewling)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_brewmaster(&mut self, a0: Entity) {
        (self.kits.brewlings.teardown_brewmaster)(self, a0)
    }
    #[inline]
    pub fn tick_brewmaster(&mut self) {
        (self.kits.brewlings.tick_brewmaster)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_cinder_dash: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `brewlings::cast_cinder_dash` invoked with stub KitCalls")
    },
    cast_dispel_magic: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `brewlings::cast_dispel_magic` invoked with stub KitCalls")
    },
    cast_hurl_boulder: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `brewlings::cast_hurl_boulder` invoked with stub KitCalls")
    },
    cast_primal_split_cancel: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `brewlings::cast_primal_split_cancel` invoked with stub KitCalls")
    },
    cast_storm_cyclone: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `brewlings::cast_storm_cyclone` invoked with stub KitCalls")
    },
    cast_wind_walk: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `brewlings::cast_wind_walk` invoked with stub KitCalls")
    },
    on_attack_landed_brewling: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `brewlings::on_attack_landed_brewling` invoked with stub KitCalls")
    },
    teardown_brewmaster: |_: &mut World, _: Entity| {
        panic!("kit call `brewlings::teardown_brewmaster` invoked with stub KitCalls")
    },
    tick_brewmaster: |_: &mut World| {
        panic!("kit call `brewlings::tick_brewmaster` invoked with stub KitCalls")
    },
};
