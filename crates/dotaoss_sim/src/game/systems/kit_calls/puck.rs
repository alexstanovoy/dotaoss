//! Generated `KitCalls` table and forwarders for `puck`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_dream_coil: fn(&mut World, CastCx) -> CastResult,
    pub cast_ethereal_jaunt: fn(&mut World, CastCx) -> CastResult,
    pub cast_illusory_orb: fn(&mut World, CastCx) -> CastResult,
    pub cast_waning_rift: fn(&mut World, CastCx) -> CastResult,
    pub latest_illusory_orb: fn(&World, Entity) -> Option<Entity>,
    pub on_disjoint_puckish: fn(&mut World, Entity, u32, u32),
    pub on_dream_coil_removed: fn(&mut World, Entity, &crate::game::Modifier),
    pub phase_shift_begins: fn(&mut World, CastCx) -> CastResult,
    pub phase_shift_ends: fn(&mut World, Entity, Target),
    pub phase_shift_holds: fn(&mut World, Entity, Target) -> bool,
    pub teardown_puck: fn(&mut World, Entity, bool),
    pub tick_puck: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_dream_coil(&mut self, a0: CastCx) -> CastResult {
        (self.kits.puck.cast_dream_coil)(self, a0)
    }
    #[inline]
    pub fn cast_ethereal_jaunt(&mut self, a0: CastCx) -> CastResult {
        (self.kits.puck.cast_ethereal_jaunt)(self, a0)
    }
    #[inline]
    pub fn cast_illusory_orb(&mut self, a0: CastCx) -> CastResult {
        (self.kits.puck.cast_illusory_orb)(self, a0)
    }
    #[inline]
    pub fn cast_waning_rift(&mut self, a0: CastCx) -> CastResult {
        (self.kits.puck.cast_waning_rift)(self, a0)
    }
    #[inline]
    pub fn latest_illusory_orb(&self, a0: Entity) -> Option<Entity> {
        (self.kits.puck.latest_illusory_orb)(self, a0)
    }
    #[inline]
    pub fn on_disjoint_puckish(&mut self, a0: Entity, a1: u32, a2: u32) {
        (self.kits.puck.on_disjoint_puckish)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_dream_coil_removed(&mut self, a0: Entity, a1: &crate::game::Modifier) {
        (self.kits.puck.on_dream_coil_removed)(self, a0, a1)
    }
    #[inline]
    pub fn phase_shift_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.puck.phase_shift_begins)(self, a0)
    }
    #[inline]
    pub fn phase_shift_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.puck.phase_shift_ends)(self, a0, a1)
    }
    #[inline]
    pub fn phase_shift_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.puck.phase_shift_holds)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_puck(&mut self, a0: Entity, a1: bool) {
        (self.kits.puck.teardown_puck)(self, a0, a1)
    }
    #[inline]
    pub fn tick_puck(&mut self) {
        (self.kits.puck.tick_puck)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_dream_coil: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `puck::cast_dream_coil` invoked with stub KitCalls")
    },
    cast_ethereal_jaunt: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `puck::cast_ethereal_jaunt` invoked with stub KitCalls")
    },
    cast_illusory_orb: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `puck::cast_illusory_orb` invoked with stub KitCalls")
    },
    cast_waning_rift: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `puck::cast_waning_rift` invoked with stub KitCalls")
    },
    latest_illusory_orb: |_: &World, _: Entity| -> Option<Entity> {
        panic!("kit call `puck::latest_illusory_orb` invoked with stub KitCalls")
    },
    on_disjoint_puckish: |_: &mut World, _: Entity, _: u32, _: u32| {
        panic!("kit call `puck::on_disjoint_puckish` invoked with stub KitCalls")
    },
    on_dream_coil_removed: |_: &mut World, _: Entity, _: &crate::game::Modifier| {
        panic!("kit call `puck::on_dream_coil_removed` invoked with stub KitCalls")
    },
    phase_shift_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `puck::phase_shift_begins` invoked with stub KitCalls")
    },
    phase_shift_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `puck::phase_shift_ends` invoked with stub KitCalls")
    },
    phase_shift_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `puck::phase_shift_holds` invoked with stub KitCalls")
    },
    teardown_puck: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `puck::teardown_puck` invoked with stub KitCalls")
    },
    tick_puck: |_: &mut World| panic!("kit call `puck::tick_puck` invoked with stub KitCalls"),
};
