//! Generated `KitCalls` table and forwarders for `bristleback`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, TrackingProjectile, World};
use dotaoss_proto::AbilityId as Ab;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_bristleback_scepter: fn(&mut World, CastCx) -> CastResult,
    pub cast_hairball: fn(&mut World, CastCx) -> CastResult,
    pub cast_quill_spray: fn(&mut World, CastCx) -> CastResult,
    pub cast_viscous_nasal_goo: fn(&mut World, CastCx) -> CastResult,
    pub on_ability_cast_warpath: fn(&mut World, Entity, Ab),
    pub on_damage_bristleback: fn(&mut World, &[Landed]),
    pub teardown_bristleback: fn(&mut World, Entity, bool),
    pub tick_bristleback: fn(&mut World),
    pub viscous_nasal_goo_impact: fn(&mut World, TrackingProjectile),
}

impl World {
    #[inline]
    pub fn cast_bristleback_scepter(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bristleback.cast_bristleback_scepter)(self, a0)
    }
    #[inline]
    pub fn cast_hairball(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bristleback.cast_hairball)(self, a0)
    }
    #[inline]
    pub fn cast_quill_spray(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bristleback.cast_quill_spray)(self, a0)
    }
    #[inline]
    pub fn cast_viscous_nasal_goo(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bristleback.cast_viscous_nasal_goo)(self, a0)
    }
    #[inline]
    pub fn on_ability_cast_warpath(&mut self, a0: Entity, a1: Ab) {
        (self.kits.bristleback.on_ability_cast_warpath)(self, a0, a1)
    }
    #[inline]
    pub fn on_damage_bristleback(&mut self, a0: &[Landed]) {
        (self.kits.bristleback.on_damage_bristleback)(self, a0)
    }
    #[inline]
    pub fn teardown_bristleback(&mut self, a0: Entity, a1: bool) {
        (self.kits.bristleback.teardown_bristleback)(self, a0, a1)
    }
    #[inline]
    pub fn tick_bristleback(&mut self) {
        (self.kits.bristleback.tick_bristleback)(self)
    }
    #[inline]
    pub fn viscous_nasal_goo_impact(&mut self, a0: TrackingProjectile) {
        (self.kits.bristleback.viscous_nasal_goo_impact)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_bristleback_scepter: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bristleback::cast_bristleback_scepter` invoked with stub KitCalls")
    },
    cast_hairball: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bristleback::cast_hairball` invoked with stub KitCalls")
    },
    cast_quill_spray: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bristleback::cast_quill_spray` invoked with stub KitCalls")
    },
    cast_viscous_nasal_goo: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bristleback::cast_viscous_nasal_goo` invoked with stub KitCalls")
    },
    on_ability_cast_warpath: |_: &mut World, _: Entity, _: Ab| {
        panic!("kit call `bristleback::on_ability_cast_warpath` invoked with stub KitCalls")
    },
    on_damage_bristleback: |_: &mut World, _: &[Landed]| {
        panic!("kit call `bristleback::on_damage_bristleback` invoked with stub KitCalls")
    },
    teardown_bristleback: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `bristleback::teardown_bristleback` invoked with stub KitCalls")
    },
    tick_bristleback: |_: &mut World| {
        panic!("kit call `bristleback::tick_bristleback` invoked with stub KitCalls")
    },
    viscous_nasal_goo_impact: |_: &mut World, _: TrackingProjectile| {
        panic!("kit call `bristleback::viscous_nasal_goo_impact` invoked with stub KitCalls")
    },
};
