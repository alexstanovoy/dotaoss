//! Generated `KitCalls` table and forwarders for `dawnbreaker`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_celestial_hammer: fn(&mut World, CastCx) -> CastResult,
    pub cast_converge: fn(&mut World, CastCx) -> CastResult,
    pub cast_dawnbreaker_land: fn(&mut World, CastCx) -> CastResult,
    pub cast_starbreaker: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_dawnbreaker: fn(&mut World, Entity, Entity, dotaoss_core::Damage),
    pub solar_guardian_cancel: fn(&mut World, Entity, Target),
    pub solar_guardian_complete: fn(&mut World, Entity, Target),
    pub solar_guardian_during: fn(&mut World, Entity, Target) -> bool,
    pub solar_guardian_start: fn(&mut World, CastCx) -> CastResult,
    pub teardown_dawnbreaker: fn(&mut World, Entity, bool),
    pub tick_dawnbreaker: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_celestial_hammer(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dawnbreaker.cast_celestial_hammer)(self, a0)
    }
    #[inline]
    pub fn cast_converge(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dawnbreaker.cast_converge)(self, a0)
    }
    #[inline]
    pub fn cast_dawnbreaker_land(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dawnbreaker.cast_dawnbreaker_land)(self, a0)
    }
    #[inline]
    pub fn cast_starbreaker(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dawnbreaker.cast_starbreaker)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_dawnbreaker(
        &mut self,
        a0: Entity,
        a1: Entity,
        a2: dotaoss_core::Damage,
    ) {
        (self.kits.dawnbreaker.on_attack_landed_dawnbreaker)(self, a0, a1, a2)
    }
    #[inline]
    pub fn solar_guardian_cancel(&mut self, a0: Entity, a1: Target) {
        (self.kits.dawnbreaker.solar_guardian_cancel)(self, a0, a1)
    }
    #[inline]
    pub fn solar_guardian_complete(&mut self, a0: Entity, a1: Target) {
        (self.kits.dawnbreaker.solar_guardian_complete)(self, a0, a1)
    }
    #[inline]
    pub fn solar_guardian_during(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.dawnbreaker.solar_guardian_during)(self, a0, a1)
    }
    #[inline]
    pub fn solar_guardian_start(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dawnbreaker.solar_guardian_start)(self, a0)
    }
    #[inline]
    pub fn teardown_dawnbreaker(&mut self, a0: Entity, a1: bool) {
        (self.kits.dawnbreaker.teardown_dawnbreaker)(self, a0, a1)
    }
    #[inline]
    pub fn tick_dawnbreaker(&mut self) {
        (self.kits.dawnbreaker.tick_dawnbreaker)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_celestial_hammer: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dawnbreaker::cast_celestial_hammer` invoked with stub KitCalls")
    },
    cast_converge: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dawnbreaker::cast_converge` invoked with stub KitCalls")
    },
    cast_dawnbreaker_land: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dawnbreaker::cast_dawnbreaker_land` invoked with stub KitCalls")
    },
    cast_starbreaker: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dawnbreaker::cast_starbreaker` invoked with stub KitCalls")
    },
    on_attack_landed_dawnbreaker: |_: &mut World, _: Entity, _: Entity, _: dotaoss_core::Damage| {
        panic!("kit call `dawnbreaker::on_attack_landed_dawnbreaker` invoked with stub KitCalls")
    },
    solar_guardian_cancel: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `dawnbreaker::solar_guardian_cancel` invoked with stub KitCalls")
    },
    solar_guardian_complete: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `dawnbreaker::solar_guardian_complete` invoked with stub KitCalls")
    },
    solar_guardian_during: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `dawnbreaker::solar_guardian_during` invoked with stub KitCalls")
    },
    solar_guardian_start: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dawnbreaker::solar_guardian_start` invoked with stub KitCalls")
    },
    teardown_dawnbreaker: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `dawnbreaker::teardown_dawnbreaker` invoked with stub KitCalls")
    },
    tick_dawnbreaker: |_: &mut World| {
        panic!("kit call `dawnbreaker::tick_dawnbreaker` invoked with stub KitCalls")
    },
};
