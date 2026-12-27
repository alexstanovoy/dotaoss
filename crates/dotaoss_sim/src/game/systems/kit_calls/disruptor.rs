//! Generated `KitCalls` table and forwarders for `disruptor`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::Vec2;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_glimpse: fn(&mut World, CastCx) -> CastResult,
    pub cast_kinetic_fence: fn(&mut World, CastCx) -> CastResult,
    pub cast_kinetic_field: fn(&mut World, CastCx) -> CastResult,
    pub cast_static_storm: fn(&mut World, CastCx) -> CastResult,
    pub cast_thunder_strike: fn(&mut World, CastCx) -> CastResult,
    pub enforce_disruptor_barriers: fn(&mut World, &[(Entity, Vec2)]),
    pub on_damage_disruptor: fn(&mut World, &[Landed]),
    pub release_from_kinetic_fields: fn(&mut World, Entity, Vec2),
    pub teardown_disruptor: fn(&mut World, Entity, bool),
    pub tick_disruptor: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_glimpse(&mut self, a0: CastCx) -> CastResult {
        (self.kits.disruptor.cast_glimpse)(self, a0)
    }
    #[inline]
    pub fn cast_kinetic_fence(&mut self, a0: CastCx) -> CastResult {
        (self.kits.disruptor.cast_kinetic_fence)(self, a0)
    }
    #[inline]
    pub fn cast_kinetic_field(&mut self, a0: CastCx) -> CastResult {
        (self.kits.disruptor.cast_kinetic_field)(self, a0)
    }
    #[inline]
    pub fn cast_static_storm(&mut self, a0: CastCx) -> CastResult {
        (self.kits.disruptor.cast_static_storm)(self, a0)
    }
    #[inline]
    pub fn cast_thunder_strike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.disruptor.cast_thunder_strike)(self, a0)
    }
    #[inline]
    pub fn enforce_disruptor_barriers(&mut self, a0: &[(Entity, Vec2)]) {
        (self.kits.disruptor.enforce_disruptor_barriers)(self, a0)
    }
    #[inline]
    pub fn on_damage_disruptor(&mut self, a0: &[Landed]) {
        (self.kits.disruptor.on_damage_disruptor)(self, a0)
    }
    #[inline]
    pub fn release_from_kinetic_fields(&mut self, a0: Entity, a1: Vec2) {
        (self.kits.disruptor.release_from_kinetic_fields)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_disruptor(&mut self, a0: Entity, a1: bool) {
        (self.kits.disruptor.teardown_disruptor)(self, a0, a1)
    }
    #[inline]
    pub fn tick_disruptor(&mut self) {
        (self.kits.disruptor.tick_disruptor)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_glimpse: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `disruptor::cast_glimpse` invoked with stub KitCalls")
    },
    cast_kinetic_fence: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `disruptor::cast_kinetic_fence` invoked with stub KitCalls")
    },
    cast_kinetic_field: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `disruptor::cast_kinetic_field` invoked with stub KitCalls")
    },
    cast_static_storm: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `disruptor::cast_static_storm` invoked with stub KitCalls")
    },
    cast_thunder_strike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `disruptor::cast_thunder_strike` invoked with stub KitCalls")
    },
    enforce_disruptor_barriers: |_: &mut World, _: &[(Entity, Vec2)]| {
        panic!("kit call `disruptor::enforce_disruptor_barriers` invoked with stub KitCalls")
    },
    on_damage_disruptor: |_: &mut World, _: &[Landed]| {
        panic!("kit call `disruptor::on_damage_disruptor` invoked with stub KitCalls")
    },
    release_from_kinetic_fields: |_: &mut World, _: Entity, _: Vec2| {
        panic!("kit call `disruptor::release_from_kinetic_fields` invoked with stub KitCalls")
    },
    teardown_disruptor: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `disruptor::teardown_disruptor` invoked with stub KitCalls")
    },
    tick_disruptor: |_: &mut World| {
        panic!("kit call `disruptor::tick_disruptor` invoked with stub KitCalls")
    },
};
