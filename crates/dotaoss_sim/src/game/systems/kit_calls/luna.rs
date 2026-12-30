//! Generated `KitCalls` table and forwarders for `luna`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, TrackingProjectile, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_eclipse: fn(&mut World, CastCx) -> CastResult,
    pub cast_lucent_beam: fn(&mut World, CastCx) -> CastResult,
    pub cast_lunar_orbit: fn(&mut World, CastCx) -> CastResult,
    pub land_moon_glaive: fn(&mut World, Entity, TrackingProjectile),
    pub on_attack_landed_moon_glaives: fn(&mut World, &Landed),
    pub tick_luna: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_eclipse(&mut self, a0: CastCx) -> CastResult {
        (self.kits.luna.cast_eclipse)(self, a0)
    }
    #[inline]
    pub fn cast_lucent_beam(&mut self, a0: CastCx) -> CastResult {
        (self.kits.luna.cast_lucent_beam)(self, a0)
    }
    #[inline]
    pub fn cast_lunar_orbit(&mut self, a0: CastCx) -> CastResult {
        (self.kits.luna.cast_lunar_orbit)(self, a0)
    }
    #[inline]
    pub fn land_moon_glaive(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.luna.land_moon_glaive)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_moon_glaives(&mut self, a0: &Landed) {
        (self.kits.luna.on_attack_landed_moon_glaives)(self, a0)
    }
    #[inline]
    pub fn tick_luna(&mut self) {
        (self.kits.luna.tick_luna)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_eclipse: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `luna::cast_eclipse` invoked with stub KitCalls")
    },
    cast_lucent_beam: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `luna::cast_lucent_beam` invoked with stub KitCalls")
    },
    cast_lunar_orbit: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `luna::cast_lunar_orbit` invoked with stub KitCalls")
    },
    land_moon_glaive: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `luna::land_moon_glaive` invoked with stub KitCalls")
    },
    on_attack_landed_moon_glaives: |_: &mut World, _: &Landed| {
        panic!("kit call `luna::on_attack_landed_moon_glaives` invoked with stub KitCalls")
    },
    tick_luna: |_: &mut World| panic!("kit call `luna::tick_luna` invoked with stub KitCalls"),
};
