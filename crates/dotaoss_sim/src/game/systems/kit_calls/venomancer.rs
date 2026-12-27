//! Generated `KitCalls` table and forwarders for `venomancer`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, RemovalReason, TrackingProjectile, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_noxious_plague: fn(&mut World, CastCx) -> CastResult,
    pub cast_plague_ward: fn(&mut World, CastCx) -> CastResult,
    pub cast_snakebite: fn(&mut World, CastCx) -> CastResult,
    pub cast_venomous_gale: fn(&mut World, CastCx) -> CastResult,
    pub land_spread_plague: fn(&mut World, Entity, TrackingProjectile),
    pub noxious_plague_impact: fn(&mut World, TrackingProjectile),
    pub on_attack_landed_venomancer: fn(&mut World, Entity, Entity),
    pub on_noxious_plague_removed: fn(&mut World, Entity, Entity, RemovalReason),
    pub tick_venomous_gales: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_noxious_plague(&mut self, a0: CastCx) -> CastResult {
        (self.kits.venomancer.cast_noxious_plague)(self, a0)
    }
    #[inline]
    pub fn cast_plague_ward(&mut self, a0: CastCx) -> CastResult {
        (self.kits.venomancer.cast_plague_ward)(self, a0)
    }
    #[inline]
    pub fn cast_snakebite(&mut self, a0: CastCx) -> CastResult {
        (self.kits.venomancer.cast_snakebite)(self, a0)
    }
    #[inline]
    pub fn cast_venomous_gale(&mut self, a0: CastCx) -> CastResult {
        (self.kits.venomancer.cast_venomous_gale)(self, a0)
    }
    #[inline]
    pub fn land_spread_plague(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.venomancer.land_spread_plague)(self, a0, a1)
    }
    #[inline]
    pub fn noxious_plague_impact(&mut self, a0: TrackingProjectile) {
        (self.kits.venomancer.noxious_plague_impact)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_venomancer(&mut self, a0: Entity, a1: Entity) {
        (self.kits.venomancer.on_attack_landed_venomancer)(self, a0, a1)
    }
    #[inline]
    pub fn on_noxious_plague_removed(&mut self, a0: Entity, a1: Entity, a2: RemovalReason) {
        (self.kits.venomancer.on_noxious_plague_removed)(self, a0, a1, a2)
    }
    #[inline]
    pub fn tick_venomous_gales(&mut self) {
        (self.kits.venomancer.tick_venomous_gales)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_noxious_plague: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `venomancer::cast_noxious_plague` invoked with stub KitCalls")
    },
    cast_plague_ward: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `venomancer::cast_plague_ward` invoked with stub KitCalls")
    },
    cast_snakebite: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `venomancer::cast_snakebite` invoked with stub KitCalls")
    },
    cast_venomous_gale: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `venomancer::cast_venomous_gale` invoked with stub KitCalls")
    },
    land_spread_plague: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `venomancer::land_spread_plague` invoked with stub KitCalls")
    },
    noxious_plague_impact: |_: &mut World, _: TrackingProjectile| {
        panic!("kit call `venomancer::noxious_plague_impact` invoked with stub KitCalls")
    },
    on_attack_landed_venomancer: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `venomancer::on_attack_landed_venomancer` invoked with stub KitCalls")
    },
    on_noxious_plague_removed: |_: &mut World, _: Entity, _: Entity, _: RemovalReason| {
        panic!("kit call `venomancer::on_noxious_plague_removed` invoked with stub KitCalls")
    },
    tick_venomous_gales: |_: &mut World| {
        panic!("kit call `venomancer::tick_venomous_gales` invoked with stub KitCalls")
    },
};
