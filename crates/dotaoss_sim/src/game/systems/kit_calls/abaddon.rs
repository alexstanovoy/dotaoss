//! Generated `KitCalls` table and forwarders for `abaddon`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, RemovalReason, TrackingProjectile, World};
use dotaoss_proto::{EffectId as Ef, Fixed};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_aphotic_shield: fn(&mut World, CastCx) -> CastResult,
    pub cast_borrowed_time: fn(&mut World, CastCx) -> CastResult,
    pub cast_mist_coil: fn(&mut World, CastCx) -> CastResult,
    pub mist_coil_impact: fn(&mut World, TrackingProjectile),
    pub on_aphotic_shield_removed: fn(&mut World, Entity, RemovalReason),
    pub on_attack_landed_abaddon: fn(&mut World, Entity, Entity),
    pub on_barrier_absorbed: fn(&mut World, Entity, Ef, dotaoss_core::Damage, bool),
    pub on_damage_abaddon: fn(&mut World, &[Landed]),
    pub teardown_abaddon: fn(&mut World, Entity, bool),
    pub tell_borrowed_time_heal: fn(&mut World, Entity, Fixed),
    pub trigger_borrowed_time_dispel: fn(&mut World, Entity),
}

impl World {
    #[inline]
    pub fn cast_aphotic_shield(&mut self, a0: CastCx) -> CastResult {
        (self.kits.abaddon.cast_aphotic_shield)(self, a0)
    }
    #[inline]
    pub fn cast_borrowed_time(&mut self, a0: CastCx) -> CastResult {
        (self.kits.abaddon.cast_borrowed_time)(self, a0)
    }
    #[inline]
    pub fn cast_mist_coil(&mut self, a0: CastCx) -> CastResult {
        (self.kits.abaddon.cast_mist_coil)(self, a0)
    }
    #[inline]
    pub fn mist_coil_impact(&mut self, a0: TrackingProjectile) {
        (self.kits.abaddon.mist_coil_impact)(self, a0)
    }
    #[inline]
    pub fn on_aphotic_shield_removed(&mut self, a0: Entity, a1: RemovalReason) {
        (self.kits.abaddon.on_aphotic_shield_removed)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_abaddon(&mut self, a0: Entity, a1: Entity) {
        (self.kits.abaddon.on_attack_landed_abaddon)(self, a0, a1)
    }
    #[inline]
    pub fn on_barrier_absorbed(&mut self, a0: Entity, a1: Ef, a2: dotaoss_core::Damage, a3: bool) {
        (self.kits.abaddon.on_barrier_absorbed)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn on_damage_abaddon(&mut self, a0: &[Landed]) {
        (self.kits.abaddon.on_damage_abaddon)(self, a0)
    }
    #[inline]
    pub fn teardown_abaddon(&mut self, a0: Entity, a1: bool) {
        (self.kits.abaddon.teardown_abaddon)(self, a0, a1)
    }
    #[inline]
    pub fn tell_borrowed_time_heal(&mut self, a0: Entity, a1: Fixed) {
        (self.kits.abaddon.tell_borrowed_time_heal)(self, a0, a1)
    }
    #[inline]
    pub fn trigger_borrowed_time_dispel(&mut self, a0: Entity) {
        (self.kits.abaddon.trigger_borrowed_time_dispel)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_aphotic_shield: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `abaddon::cast_aphotic_shield` invoked with stub KitCalls")
    },
    cast_borrowed_time: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `abaddon::cast_borrowed_time` invoked with stub KitCalls")
    },
    cast_mist_coil: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `abaddon::cast_mist_coil` invoked with stub KitCalls")
    },
    mist_coil_impact: |_: &mut World, _: TrackingProjectile| {
        panic!("kit call `abaddon::mist_coil_impact` invoked with stub KitCalls")
    },
    on_aphotic_shield_removed: |_: &mut World, _: Entity, _: RemovalReason| {
        panic!("kit call `abaddon::on_aphotic_shield_removed` invoked with stub KitCalls")
    },
    on_attack_landed_abaddon: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `abaddon::on_attack_landed_abaddon` invoked with stub KitCalls")
    },
    on_barrier_absorbed: |_: &mut World, _: Entity, _: Ef, _: dotaoss_core::Damage, _: bool| {
        panic!("kit call `abaddon::on_barrier_absorbed` invoked with stub KitCalls")
    },
    on_damage_abaddon: |_: &mut World, _: &[Landed]| {
        panic!("kit call `abaddon::on_damage_abaddon` invoked with stub KitCalls")
    },
    teardown_abaddon: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `abaddon::teardown_abaddon` invoked with stub KitCalls")
    },
    tell_borrowed_time_heal: |_: &mut World, _: Entity, _: Fixed| {
        panic!("kit call `abaddon::tell_borrowed_time_heal` invoked with stub KitCalls")
    },
    trigger_borrowed_time_dispel: |_: &mut World, _: Entity| {
        panic!("kit call `abaddon::trigger_borrowed_time_dispel` invoked with stub KitCalls")
    },
};
