//! Generated `KitCalls` table and forwarders for `huskar`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, HitEffect, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_berserkers_blood: fn(&mut World, CastCx) -> CastResult,
    pub cast_burning_spear: fn(&mut World, CastCx) -> CastResult,
    pub cast_inner_fire: fn(&mut World, CastCx) -> CastResult,
    pub cast_life_break: fn(&mut World, CastCx) -> CastResult,
    pub maybe_consume_burning_spear: fn(&mut World, Entity, Entity) -> HitEffect,
    pub on_attack_landed_huskar: fn(&mut World, Entity, Entity, HitEffect),
    pub pay_blood_magic_cost: fn(&mut World, Entity, i32) -> bool,
    pub teardown_huskar: fn(&mut World, Entity, bool),
    pub tick_huskar: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_berserkers_blood(&mut self, a0: CastCx) -> CastResult {
        (self.kits.huskar.cast_berserkers_blood)(self, a0)
    }
    #[inline]
    pub fn cast_burning_spear(&mut self, a0: CastCx) -> CastResult {
        (self.kits.huskar.cast_burning_spear)(self, a0)
    }
    #[inline]
    pub fn cast_inner_fire(&mut self, a0: CastCx) -> CastResult {
        (self.kits.huskar.cast_inner_fire)(self, a0)
    }
    #[inline]
    pub fn cast_life_break(&mut self, a0: CastCx) -> CastResult {
        (self.kits.huskar.cast_life_break)(self, a0)
    }
    #[inline]
    pub fn maybe_consume_burning_spear(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.huskar.maybe_consume_burning_spear)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_huskar(&mut self, a0: Entity, a1: Entity, a2: HitEffect) {
        (self.kits.huskar.on_attack_landed_huskar)(self, a0, a1, a2)
    }
    #[inline]
    pub fn pay_blood_magic_cost(&mut self, a0: Entity, a1: i32) -> bool {
        (self.kits.huskar.pay_blood_magic_cost)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_huskar(&mut self, a0: Entity, a1: bool) {
        (self.kits.huskar.teardown_huskar)(self, a0, a1)
    }
    #[inline]
    pub fn tick_huskar(&mut self) {
        (self.kits.huskar.tick_huskar)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_berserkers_blood: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `huskar::cast_berserkers_blood` invoked with stub KitCalls")
    },
    cast_burning_spear: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `huskar::cast_burning_spear` invoked with stub KitCalls")
    },
    cast_inner_fire: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `huskar::cast_inner_fire` invoked with stub KitCalls")
    },
    cast_life_break: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `huskar::cast_life_break` invoked with stub KitCalls")
    },
    maybe_consume_burning_spear: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!("kit call `huskar::maybe_consume_burning_spear` invoked with stub KitCalls")
    },
    on_attack_landed_huskar: |_: &mut World, _: Entity, _: Entity, _: HitEffect| {
        panic!("kit call `huskar::on_attack_landed_huskar` invoked with stub KitCalls")
    },
    pay_blood_magic_cost: |_: &mut World, _: Entity, _: i32| -> bool {
        panic!("kit call `huskar::pay_blood_magic_cost` invoked with stub KitCalls")
    },
    teardown_huskar: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `huskar::teardown_huskar` invoked with stub KitCalls")
    },
    tick_huskar: |_: &mut World| {
        panic!("kit call `huskar::tick_huskar` invoked with stub KitCalls")
    },
};
