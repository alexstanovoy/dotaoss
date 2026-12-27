//! Generated `KitCalls` table and forwarders for `slardar`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_corrosive_haze: fn(&mut World, CastCx) -> CastResult,
    pub cast_guardian_sprint: fn(&mut World, CastCx) -> CastResult,
    pub cast_slithereen_crush: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_slardar: fn(&mut World, Entity, Entity),
    pub teardown_slardar: fn(&mut World, Entity, bool),
    pub tick_slardar: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_corrosive_haze(&mut self, a0: CastCx) -> CastResult {
        (self.kits.slardar.cast_corrosive_haze)(self, a0)
    }
    #[inline]
    pub fn cast_guardian_sprint(&mut self, a0: CastCx) -> CastResult {
        (self.kits.slardar.cast_guardian_sprint)(self, a0)
    }
    #[inline]
    pub fn cast_slithereen_crush(&mut self, a0: CastCx) -> CastResult {
        (self.kits.slardar.cast_slithereen_crush)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_slardar(&mut self, a0: Entity, a1: Entity) {
        (self.kits.slardar.on_attack_landed_slardar)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_slardar(&mut self, a0: Entity, a1: bool) {
        (self.kits.slardar.teardown_slardar)(self, a0, a1)
    }
    #[inline]
    pub fn tick_slardar(&mut self) {
        (self.kits.slardar.tick_slardar)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_corrosive_haze: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `slardar::cast_corrosive_haze` invoked with stub KitCalls")
    },
    cast_guardian_sprint: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `slardar::cast_guardian_sprint` invoked with stub KitCalls")
    },
    cast_slithereen_crush: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `slardar::cast_slithereen_crush` invoked with stub KitCalls")
    },
    on_attack_landed_slardar: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `slardar::on_attack_landed_slardar` invoked with stub KitCalls")
    },
    teardown_slardar: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `slardar::teardown_slardar` invoked with stub KitCalls")
    },
    tick_slardar: |_: &mut World| {
        panic!("kit call `slardar::tick_slardar` invoked with stub KitCalls")
    },
};
