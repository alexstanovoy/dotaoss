//! Generated `KitCalls` table and forwarders for `spectre`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_dispersion: fn(&mut World, CastCx) -> CastResult,
    pub cast_haunt: fn(&mut World, CastCx) -> CastResult,
    pub cast_reality: fn(&mut World, CastCx) -> CastResult,
    pub cast_shadow_step: fn(&mut World, CastCx) -> CastResult,
    pub cast_spectral_dagger: fn(&mut World, CastCx) -> CastResult,
    pub on_damage_spectre: fn(&mut World, &[Landed]),
    pub teardown_spectre: fn(&mut World, Entity, bool),
    pub tend_spectre_illusions: fn(&mut World),
    pub tick_spectre: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_dispersion(&mut self, a0: CastCx) -> CastResult {
        (self.kits.spectre.cast_dispersion)(self, a0)
    }
    #[inline]
    pub fn cast_haunt(&mut self, a0: CastCx) -> CastResult {
        (self.kits.spectre.cast_haunt)(self, a0)
    }
    #[inline]
    pub fn cast_reality(&mut self, a0: CastCx) -> CastResult {
        (self.kits.spectre.cast_reality)(self, a0)
    }
    #[inline]
    pub fn cast_shadow_step(&mut self, a0: CastCx) -> CastResult {
        (self.kits.spectre.cast_shadow_step)(self, a0)
    }
    #[inline]
    pub fn cast_spectral_dagger(&mut self, a0: CastCx) -> CastResult {
        (self.kits.spectre.cast_spectral_dagger)(self, a0)
    }
    #[inline]
    pub fn on_damage_spectre(&mut self, a0: &[Landed]) {
        (self.kits.spectre.on_damage_spectre)(self, a0)
    }
    #[inline]
    pub fn teardown_spectre(&mut self, a0: Entity, a1: bool) {
        (self.kits.spectre.teardown_spectre)(self, a0, a1)
    }
    #[inline]
    pub fn tend_spectre_illusions(&mut self) {
        (self.kits.spectre.tend_spectre_illusions)(self)
    }
    #[inline]
    pub fn tick_spectre(&mut self) {
        (self.kits.spectre.tick_spectre)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_dispersion: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `spectre::cast_dispersion` invoked with stub KitCalls")
    },
    cast_haunt: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `spectre::cast_haunt` invoked with stub KitCalls")
    },
    cast_reality: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `spectre::cast_reality` invoked with stub KitCalls")
    },
    cast_shadow_step: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `spectre::cast_shadow_step` invoked with stub KitCalls")
    },
    cast_spectral_dagger: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `spectre::cast_spectral_dagger` invoked with stub KitCalls")
    },
    on_damage_spectre: |_: &mut World, _: &[Landed]| {
        panic!("kit call `spectre::on_damage_spectre` invoked with stub KitCalls")
    },
    teardown_spectre: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `spectre::teardown_spectre` invoked with stub KitCalls")
    },
    tend_spectre_illusions: |_: &mut World| {
        panic!("kit call `spectre::tend_spectre_illusions` invoked with stub KitCalls")
    },
    tick_spectre: |_: &mut World| {
        panic!("kit call `spectre::tick_spectre` invoked with stub KitCalls")
    },
};
