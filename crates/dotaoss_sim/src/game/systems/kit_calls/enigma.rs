//! Generated `KitCalls` table and forwarders for `enigma`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, GroundZone, World};
use dotaoss_core::ModifierKind as Mk;
use dotaoss_proto::{Fixed, Target};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub black_hole_begins: fn(&mut World, CastCx) -> CastResult,
    pub black_hole_during: fn(&mut World, Entity, Target) -> bool,
    pub black_hole_ends: fn(&mut World, Entity, Target),
    pub cast_demonic_conversion: fn(&mut World, CastCx) -> CastResult,
    pub cast_malefice: fn(&mut World, CastCx) -> CastResult,
    pub cast_midnight_pulse: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_enigma: fn(&mut World, Entity, Entity),
    pub pulse_malefice: fn(&mut World, Entity, Entity, Mk),
    pub pulse_midnight_pulse: fn(&mut World, &GroundZone, Fixed),
    pub spawn_malefice_eidolons: fn(&mut World, Entity, Entity, u8),
    pub teardown_enigma: fn(&mut World, Entity, bool),
    pub tick_enigma: fn(&mut World),
}

impl World {
    #[inline]
    pub fn black_hole_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.enigma.black_hole_begins)(self, a0)
    }
    #[inline]
    pub fn black_hole_during(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.enigma.black_hole_during)(self, a0, a1)
    }
    #[inline]
    pub fn black_hole_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.enigma.black_hole_ends)(self, a0, a1)
    }
    #[inline]
    pub fn cast_demonic_conversion(&mut self, a0: CastCx) -> CastResult {
        (self.kits.enigma.cast_demonic_conversion)(self, a0)
    }
    #[inline]
    pub fn cast_malefice(&mut self, a0: CastCx) -> CastResult {
        (self.kits.enigma.cast_malefice)(self, a0)
    }
    #[inline]
    pub fn cast_midnight_pulse(&mut self, a0: CastCx) -> CastResult {
        (self.kits.enigma.cast_midnight_pulse)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_enigma(&mut self, a0: Entity, a1: Entity) {
        (self.kits.enigma.on_attack_landed_enigma)(self, a0, a1)
    }
    #[inline]
    pub fn pulse_malefice(&mut self, a0: Entity, a1: Entity, a2: Mk) {
        (self.kits.enigma.pulse_malefice)(self, a0, a1, a2)
    }
    #[inline]
    pub fn pulse_midnight_pulse(&mut self, a0: &GroundZone, a1: Fixed) {
        (self.kits.enigma.pulse_midnight_pulse)(self, a0, a1)
    }
    #[inline]
    pub fn spawn_malefice_eidolons(&mut self, a0: Entity, a1: Entity, a2: u8) {
        (self.kits.enigma.spawn_malefice_eidolons)(self, a0, a1, a2)
    }
    #[inline]
    pub fn teardown_enigma(&mut self, a0: Entity, a1: bool) {
        (self.kits.enigma.teardown_enigma)(self, a0, a1)
    }
    #[inline]
    pub fn tick_enigma(&mut self) {
        (self.kits.enigma.tick_enigma)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    black_hole_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `enigma::black_hole_begins` invoked with stub KitCalls")
    },
    black_hole_during: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `enigma::black_hole_during` invoked with stub KitCalls")
    },
    black_hole_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `enigma::black_hole_ends` invoked with stub KitCalls")
    },
    cast_demonic_conversion: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `enigma::cast_demonic_conversion` invoked with stub KitCalls")
    },
    cast_malefice: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `enigma::cast_malefice` invoked with stub KitCalls")
    },
    cast_midnight_pulse: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `enigma::cast_midnight_pulse` invoked with stub KitCalls")
    },
    on_attack_landed_enigma: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `enigma::on_attack_landed_enigma` invoked with stub KitCalls")
    },
    pulse_malefice: |_: &mut World, _: Entity, _: Entity, _: Mk| {
        panic!("kit call `enigma::pulse_malefice` invoked with stub KitCalls")
    },
    pulse_midnight_pulse: |_: &mut World, _: &GroundZone, _: Fixed| {
        panic!("kit call `enigma::pulse_midnight_pulse` invoked with stub KitCalls")
    },
    spawn_malefice_eidolons: |_: &mut World, _: Entity, _: Entity, _: u8| {
        panic!("kit call `enigma::spawn_malefice_eidolons` invoked with stub KitCalls")
    },
    teardown_enigma: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `enigma::teardown_enigma` invoked with stub KitCalls")
    },
    tick_enigma: |_: &mut World| {
        panic!("kit call `enigma::tick_enigma` invoked with stub KitCalls")
    },
};
