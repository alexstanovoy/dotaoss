//! Generated `KitCalls` table and forwarders for `jakiro`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, HitEffect, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_dual_breath: fn(&mut World, CastCx) -> CastResult,
    pub cast_ice_path: fn(&mut World, CastCx) -> CastResult,
    pub cast_liquid_fire: fn(&mut World, CastCx) -> CastResult,
    pub cast_liquid_ice: fn(&mut World, CastCx) -> CastResult,
    pub cast_macropyre: fn(&mut World, CastCx) -> CastResult,
    pub maybe_consume_jakiro_orb: fn(&mut World, Entity, Entity) -> HitEffect,
    pub on_attack_landed_jakiro: fn(&mut World, Entity, Entity, HitEffect),
    pub on_damage_jakiro: fn(&mut World, &[Landed]),
    pub teardown_jakiro: fn(&mut World, Entity, bool),
    pub tick_jakiro: fn(&mut World),
    pub trigger_double_trouble: fn(&mut World, Entity, Entity),
}

impl World {
    #[inline]
    pub fn cast_dual_breath(&mut self, a0: CastCx) -> CastResult {
        (self.kits.jakiro.cast_dual_breath)(self, a0)
    }
    #[inline]
    pub fn cast_ice_path(&mut self, a0: CastCx) -> CastResult {
        (self.kits.jakiro.cast_ice_path)(self, a0)
    }
    #[inline]
    pub fn cast_liquid_fire(&mut self, a0: CastCx) -> CastResult {
        (self.kits.jakiro.cast_liquid_fire)(self, a0)
    }
    #[inline]
    pub fn cast_liquid_ice(&mut self, a0: CastCx) -> CastResult {
        (self.kits.jakiro.cast_liquid_ice)(self, a0)
    }
    #[inline]
    pub fn cast_macropyre(&mut self, a0: CastCx) -> CastResult {
        (self.kits.jakiro.cast_macropyre)(self, a0)
    }
    #[inline]
    pub fn maybe_consume_jakiro_orb(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.jakiro.maybe_consume_jakiro_orb)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_jakiro(&mut self, a0: Entity, a1: Entity, a2: HitEffect) {
        (self.kits.jakiro.on_attack_landed_jakiro)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_damage_jakiro(&mut self, a0: &[Landed]) {
        (self.kits.jakiro.on_damage_jakiro)(self, a0)
    }
    #[inline]
    pub fn teardown_jakiro(&mut self, a0: Entity, a1: bool) {
        (self.kits.jakiro.teardown_jakiro)(self, a0, a1)
    }
    #[inline]
    pub fn tick_jakiro(&mut self) {
        (self.kits.jakiro.tick_jakiro)(self)
    }
    #[inline]
    pub fn trigger_double_trouble(&mut self, a0: Entity, a1: Entity) {
        (self.kits.jakiro.trigger_double_trouble)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_dual_breath: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `jakiro::cast_dual_breath` invoked with stub KitCalls")
    },
    cast_ice_path: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `jakiro::cast_ice_path` invoked with stub KitCalls")
    },
    cast_liquid_fire: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `jakiro::cast_liquid_fire` invoked with stub KitCalls")
    },
    cast_liquid_ice: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `jakiro::cast_liquid_ice` invoked with stub KitCalls")
    },
    cast_macropyre: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `jakiro::cast_macropyre` invoked with stub KitCalls")
    },
    maybe_consume_jakiro_orb: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!("kit call `jakiro::maybe_consume_jakiro_orb` invoked with stub KitCalls")
    },
    on_attack_landed_jakiro: |_: &mut World, _: Entity, _: Entity, _: HitEffect| {
        panic!("kit call `jakiro::on_attack_landed_jakiro` invoked with stub KitCalls")
    },
    on_damage_jakiro: |_: &mut World, _: &[Landed]| {
        panic!("kit call `jakiro::on_damage_jakiro` invoked with stub KitCalls")
    },
    teardown_jakiro: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `jakiro::teardown_jakiro` invoked with stub KitCalls")
    },
    tick_jakiro: |_: &mut World| {
        panic!("kit call `jakiro::tick_jakiro` invoked with stub KitCalls")
    },
    trigger_double_trouble: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `jakiro::trigger_double_trouble` invoked with stub KitCalls")
    },
};
