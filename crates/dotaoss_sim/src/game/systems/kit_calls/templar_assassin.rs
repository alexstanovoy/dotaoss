//! Generated `KitCalls` table and forwarders for `templar_assassin`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, HitEffect, Landed, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub break_meld: fn(&mut World, Entity),
    pub cast_meld: fn(&mut World, CastCx) -> CastResult,
    pub cast_psionic_trap: fn(&mut World, CastCx) -> CastResult,
    pub cast_psionic_trap_spring: fn(&mut World, CastCx) -> CastResult,
    pub cast_refraction: fn(&mut World, CastCx) -> CastResult,
    pub consume_meld_on_attack: fn(&mut World, Entity) -> Option<HitEffect>,
    pub on_attack_landed_templar_assassin: fn(&mut World, Entity, Entity, &Landed),
    pub psionic_projection_begins: fn(&mut World, CastCx) -> CastResult,
    pub psionic_projection_cancels: fn(&mut World, Entity, Target),
    pub psionic_projection_completes: fn(&mut World, Entity, Target),
    pub psionic_projection_holds: fn(&mut World, Entity, Target) -> bool,
    pub reset_inner_peace: fn(&mut World, Entity),
    pub teardown_templar_assassin: fn(&mut World, Entity, bool),
    pub tick_templar_assassin: fn(&mut World),
}

impl World {
    #[inline]
    pub fn break_meld(&mut self, a0: Entity) {
        (self.kits.templar_assassin.break_meld)(self, a0)
    }
    #[inline]
    pub fn cast_meld(&mut self, a0: CastCx) -> CastResult {
        (self.kits.templar_assassin.cast_meld)(self, a0)
    }
    #[inline]
    pub fn cast_psionic_trap(&mut self, a0: CastCx) -> CastResult {
        (self.kits.templar_assassin.cast_psionic_trap)(self, a0)
    }
    #[inline]
    pub fn cast_psionic_trap_spring(&mut self, a0: CastCx) -> CastResult {
        (self.kits.templar_assassin.cast_psionic_trap_spring)(self, a0)
    }
    #[inline]
    pub fn cast_refraction(&mut self, a0: CastCx) -> CastResult {
        (self.kits.templar_assassin.cast_refraction)(self, a0)
    }
    #[inline]
    pub fn consume_meld_on_attack(&mut self, a0: Entity) -> Option<HitEffect> {
        (self.kits.templar_assassin.consume_meld_on_attack)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_templar_assassin(&mut self, a0: Entity, a1: Entity, a2: &Landed) {
        (self.kits.templar_assassin.on_attack_landed_templar_assassin)(self, a0, a1, a2)
    }
    #[inline]
    pub fn psionic_projection_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.templar_assassin.psionic_projection_begins)(self, a0)
    }
    #[inline]
    pub fn psionic_projection_cancels(&mut self, a0: Entity, a1: Target) {
        (self.kits.templar_assassin.psionic_projection_cancels)(self, a0, a1)
    }
    #[inline]
    pub fn psionic_projection_completes(&mut self, a0: Entity, a1: Target) {
        (self.kits.templar_assassin.psionic_projection_completes)(self, a0, a1)
    }
    #[inline]
    pub fn psionic_projection_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.templar_assassin.psionic_projection_holds)(self, a0, a1)
    }
    #[inline]
    pub fn reset_inner_peace(&mut self, a0: Entity) {
        (self.kits.templar_assassin.reset_inner_peace)(self, a0)
    }
    #[inline]
    pub fn teardown_templar_assassin(&mut self, a0: Entity, a1: bool) {
        (self.kits.templar_assassin.teardown_templar_assassin)(self, a0, a1)
    }
    #[inline]
    pub fn tick_templar_assassin(&mut self) {
        (self.kits.templar_assassin.tick_templar_assassin)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    break_meld: |_: &mut World, _: Entity| {
        panic!("kit call `templar_assassin::break_meld` invoked with stub KitCalls")
    },
    cast_meld: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `templar_assassin::cast_meld` invoked with stub KitCalls")
    },
    cast_psionic_trap: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `templar_assassin::cast_psionic_trap` invoked with stub KitCalls")
    },
    cast_psionic_trap_spring: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `templar_assassin::cast_psionic_trap_spring` invoked with stub KitCalls")
    },
    cast_refraction: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `templar_assassin::cast_refraction` invoked with stub KitCalls")
    },
    consume_meld_on_attack: |_: &mut World, _: Entity| -> Option<HitEffect> {
        panic!("kit call `templar_assassin::consume_meld_on_attack` invoked with stub KitCalls")
    },
    on_attack_landed_templar_assassin: |_: &mut World, _: Entity, _: Entity, _: &Landed| {
        panic!(
            "kit call `templar_assassin::on_attack_landed_templar_assassin` invoked with stub KitCalls"
        )
    },
    psionic_projection_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `templar_assassin::psionic_projection_begins` invoked with stub KitCalls")
    },
    psionic_projection_cancels: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `templar_assassin::psionic_projection_cancels` invoked with stub KitCalls")
    },
    psionic_projection_completes: |_: &mut World, _: Entity, _: Target| {
        panic!(
            "kit call `templar_assassin::psionic_projection_completes` invoked with stub KitCalls"
        )
    },
    psionic_projection_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `templar_assassin::psionic_projection_holds` invoked with stub KitCalls")
    },
    reset_inner_peace: |_: &mut World, _: Entity| {
        panic!("kit call `templar_assassin::reset_inner_peace` invoked with stub KitCalls")
    },
    teardown_templar_assassin: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `templar_assassin::teardown_templar_assassin` invoked with stub KitCalls")
    },
    tick_templar_assassin: |_: &mut World| {
        panic!("kit call `templar_assassin::tick_templar_assassin` invoked with stub KitCalls")
    },
};
