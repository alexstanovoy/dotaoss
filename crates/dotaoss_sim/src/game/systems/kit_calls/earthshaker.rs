//! Generated `KitCalls` table and forwarders for `earthshaker`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, TrackingProjectile, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub apply_slugger_body_hit: fn(&mut World, Entity, Entity, i32),
    pub cast_echo_slam: fn(&mut World, CastCx) -> CastResult,
    pub cast_enchant_totem: fn(&mut World, CastCx) -> CastResult,
    pub cast_fissure: fn(&mut World, CastCx) -> CastResult,
    pub echo_slam_impact: fn(&mut World, Entity, TrackingProjectile),
    pub land_enchant_totem: fn(&mut World, Entity),
    pub on_kill_slugger: fn(&mut World, Entity, Entity),
    pub tick_earthshaker: fn(&mut World),
}

impl World {
    #[inline]
    pub fn apply_slugger_body_hit(&mut self, a0: Entity, a1: Entity, a2: i32) {
        (self.kits.earthshaker.apply_slugger_body_hit)(self, a0, a1, a2)
    }
    #[inline]
    pub fn cast_echo_slam(&mut self, a0: CastCx) -> CastResult {
        (self.kits.earthshaker.cast_echo_slam)(self, a0)
    }
    #[inline]
    pub fn cast_enchant_totem(&mut self, a0: CastCx) -> CastResult {
        (self.kits.earthshaker.cast_enchant_totem)(self, a0)
    }
    #[inline]
    pub fn cast_fissure(&mut self, a0: CastCx) -> CastResult {
        (self.kits.earthshaker.cast_fissure)(self, a0)
    }
    #[inline]
    pub fn echo_slam_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.earthshaker.echo_slam_impact)(self, a0, a1)
    }
    #[inline]
    pub fn land_enchant_totem(&mut self, a0: Entity) {
        (self.kits.earthshaker.land_enchant_totem)(self, a0)
    }
    #[inline]
    pub fn on_kill_slugger(&mut self, a0: Entity, a1: Entity) {
        (self.kits.earthshaker.on_kill_slugger)(self, a0, a1)
    }
    #[inline]
    pub fn tick_earthshaker(&mut self) {
        (self.kits.earthshaker.tick_earthshaker)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    apply_slugger_body_hit: |_: &mut World, _: Entity, _: Entity, _: i32| {
        panic!("kit call `earthshaker::apply_slugger_body_hit` invoked with stub KitCalls")
    },
    cast_echo_slam: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `earthshaker::cast_echo_slam` invoked with stub KitCalls")
    },
    cast_enchant_totem: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `earthshaker::cast_enchant_totem` invoked with stub KitCalls")
    },
    cast_fissure: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `earthshaker::cast_fissure` invoked with stub KitCalls")
    },
    echo_slam_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `earthshaker::echo_slam_impact` invoked with stub KitCalls")
    },
    land_enchant_totem: |_: &mut World, _: Entity| {
        panic!("kit call `earthshaker::land_enchant_totem` invoked with stub KitCalls")
    },
    on_kill_slugger: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `earthshaker::on_kill_slugger` invoked with stub KitCalls")
    },
    tick_earthshaker: |_: &mut World| {
        panic!("kit call `earthshaker::tick_earthshaker` invoked with stub KitCalls")
    },
};
