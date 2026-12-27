//! Generated `KitCalls` table and forwarders for `dark_seer`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_ion_shell: fn(&mut World, CastCx) -> CastResult,
    pub cast_surge: fn(&mut World, CastCx) -> CastResult,
    pub cast_vacuum: fn(&mut World, CastCx) -> CastResult,
    pub cast_wall_of_replica: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_dark_seer: fn(&mut World, Entity, Entity),
    pub on_level_up_dark_seer: fn(&mut World, Entity),
    pub pulse_ion_shell: fn(&mut World, Entity, Option<Entity>, i32),
    pub teardown_dark_seer: fn(&mut World, Entity, bool),
    pub tick_dark_seer: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_ion_shell(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dark_seer.cast_ion_shell)(self, a0)
    }
    #[inline]
    pub fn cast_surge(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dark_seer.cast_surge)(self, a0)
    }
    #[inline]
    pub fn cast_vacuum(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dark_seer.cast_vacuum)(self, a0)
    }
    #[inline]
    pub fn cast_wall_of_replica(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dark_seer.cast_wall_of_replica)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_dark_seer(&mut self, a0: Entity, a1: Entity) {
        (self.kits.dark_seer.on_attack_landed_dark_seer)(self, a0, a1)
    }
    #[inline]
    pub fn on_level_up_dark_seer(&mut self, a0: Entity) {
        (self.kits.dark_seer.on_level_up_dark_seer)(self, a0)
    }
    #[inline]
    pub fn pulse_ion_shell(&mut self, a0: Entity, a1: Option<Entity>, a2: i32) {
        (self.kits.dark_seer.pulse_ion_shell)(self, a0, a1, a2)
    }
    #[inline]
    pub fn teardown_dark_seer(&mut self, a0: Entity, a1: bool) {
        (self.kits.dark_seer.teardown_dark_seer)(self, a0, a1)
    }
    #[inline]
    pub fn tick_dark_seer(&mut self) {
        (self.kits.dark_seer.tick_dark_seer)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_ion_shell: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dark_seer::cast_ion_shell` invoked with stub KitCalls")
    },
    cast_surge: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dark_seer::cast_surge` invoked with stub KitCalls")
    },
    cast_vacuum: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dark_seer::cast_vacuum` invoked with stub KitCalls")
    },
    cast_wall_of_replica: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dark_seer::cast_wall_of_replica` invoked with stub KitCalls")
    },
    on_attack_landed_dark_seer: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `dark_seer::on_attack_landed_dark_seer` invoked with stub KitCalls")
    },
    on_level_up_dark_seer: |_: &mut World, _: Entity| {
        panic!("kit call `dark_seer::on_level_up_dark_seer` invoked with stub KitCalls")
    },
    pulse_ion_shell: |_: &mut World, _: Entity, _: Option<Entity>, _: i32| {
        panic!("kit call `dark_seer::pulse_ion_shell` invoked with stub KitCalls")
    },
    teardown_dark_seer: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `dark_seer::teardown_dark_seer` invoked with stub KitCalls")
    },
    tick_dark_seer: |_: &mut World| {
        panic!("kit call `dark_seer::tick_dark_seer` invoked with stub KitCalls")
    },
};
