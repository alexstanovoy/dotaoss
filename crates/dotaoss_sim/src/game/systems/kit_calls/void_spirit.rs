//! Generated `KitCalls` table and forwarders for `void_spirit`.

use crate::game::{CastCx, CastResult, Entity, Modifier, RemovalReason, World};
use dotaoss_proto::Vec2;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_aether_remnant: fn(&mut World, CastCx) -> CastResult,
    pub cast_astral_step: fn(&mut World, CastCx) -> CastResult,
    pub cast_dissimilate: fn(&mut World, CastCx) -> CastResult,
    pub cast_resonant_pulse: fn(&mut World, CastCx) -> CastResult,
    pub on_spirit_modifier_removed: fn(&mut World, Entity, &Modifier, RemovalReason),
    pub steer_dissimilate: fn(&mut World, Entity, Vec2) -> bool,
    pub teardown_void_spirit: fn(&mut World, Entity, bool),
    pub tick_void_spirit: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_aether_remnant(&mut self, a0: CastCx) -> CastResult {
        (self.kits.void_spirit.cast_aether_remnant)(self, a0)
    }
    #[inline]
    pub fn cast_astral_step(&mut self, a0: CastCx) -> CastResult {
        (self.kits.void_spirit.cast_astral_step)(self, a0)
    }
    #[inline]
    pub fn cast_dissimilate(&mut self, a0: CastCx) -> CastResult {
        (self.kits.void_spirit.cast_dissimilate)(self, a0)
    }
    #[inline]
    pub fn cast_resonant_pulse(&mut self, a0: CastCx) -> CastResult {
        (self.kits.void_spirit.cast_resonant_pulse)(self, a0)
    }
    #[inline]
    pub fn on_spirit_modifier_removed(&mut self, a0: Entity, a1: &Modifier, a2: RemovalReason) {
        (self.kits.void_spirit.on_spirit_modifier_removed)(self, a0, a1, a2)
    }
    #[inline]
    pub fn steer_dissimilate(&mut self, a0: Entity, a1: Vec2) -> bool {
        (self.kits.void_spirit.steer_dissimilate)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_void_spirit(&mut self, a0: Entity, a1: bool) {
        (self.kits.void_spirit.teardown_void_spirit)(self, a0, a1)
    }
    #[inline]
    pub fn tick_void_spirit(&mut self) {
        (self.kits.void_spirit.tick_void_spirit)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_aether_remnant: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `void_spirit::cast_aether_remnant` invoked with stub KitCalls")
    },
    cast_astral_step: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `void_spirit::cast_astral_step` invoked with stub KitCalls")
    },
    cast_dissimilate: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `void_spirit::cast_dissimilate` invoked with stub KitCalls")
    },
    cast_resonant_pulse: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `void_spirit::cast_resonant_pulse` invoked with stub KitCalls")
    },
    on_spirit_modifier_removed: |_: &mut World, _: Entity, _: &Modifier, _: RemovalReason| {
        panic!("kit call `void_spirit::on_spirit_modifier_removed` invoked with stub KitCalls")
    },
    steer_dissimilate: |_: &mut World, _: Entity, _: Vec2| -> bool {
        panic!("kit call `void_spirit::steer_dissimilate` invoked with stub KitCalls")
    },
    teardown_void_spirit: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `void_spirit::teardown_void_spirit` invoked with stub KitCalls")
    },
    tick_void_spirit: |_: &mut World| {
        panic!("kit call `void_spirit::tick_void_spirit` invoked with stub KitCalls")
    },
};
