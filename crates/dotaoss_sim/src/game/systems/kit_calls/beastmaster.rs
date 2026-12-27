//! Generated `KitCalls` table and forwarders for `beastmaster`.

use crate::game::{CastCx, CastResult, Entity, Landed, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_primal_roar: fn(&mut World, CastCx) -> CastResult,
    pub cast_summon_raptor: fn(&mut World, CastCx) -> CastResult,
    pub cast_summon_razorback: fn(&mut World, CastCx) -> CastResult,
    pub cast_summon_thunderhide: fn(&mut World, CastCx) -> CastResult,
    pub cast_thunderhide_slam: fn(&mut World, Entity, Target) -> Option<bool>,
    pub cast_wild_axes: fn(&mut World, CastCx) -> CastResult,
    pub clear_beastmaster_state: fn(&mut World, Entity, bool),
    pub note_thunderhide_damage: fn(&mut World, &[Landed]),
    pub on_attack_landed_beastmaster: fn(&mut World, Entity, Entity),
    pub tick_beastmaster: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_primal_roar(&mut self, a0: CastCx) -> CastResult {
        (self.kits.beastmaster.cast_primal_roar)(self, a0)
    }
    #[inline]
    pub fn cast_summon_raptor(&mut self, a0: CastCx) -> CastResult {
        (self.kits.beastmaster.cast_summon_raptor)(self, a0)
    }
    #[inline]
    pub fn cast_summon_razorback(&mut self, a0: CastCx) -> CastResult {
        (self.kits.beastmaster.cast_summon_razorback)(self, a0)
    }
    #[inline]
    pub fn cast_summon_thunderhide(&mut self, a0: CastCx) -> CastResult {
        (self.kits.beastmaster.cast_summon_thunderhide)(self, a0)
    }
    #[inline]
    pub fn cast_thunderhide_slam(&mut self, a0: Entity, a1: Target) -> Option<bool> {
        (self.kits.beastmaster.cast_thunderhide_slam)(self, a0, a1)
    }
    #[inline]
    pub fn cast_wild_axes(&mut self, a0: CastCx) -> CastResult {
        (self.kits.beastmaster.cast_wild_axes)(self, a0)
    }
    #[inline]
    pub fn clear_beastmaster_state(&mut self, a0: Entity, a1: bool) {
        (self.kits.beastmaster.clear_beastmaster_state)(self, a0, a1)
    }
    #[inline]
    pub fn note_thunderhide_damage(&mut self, a0: &[Landed]) {
        (self.kits.beastmaster.note_thunderhide_damage)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_beastmaster(&mut self, a0: Entity, a1: Entity) {
        (self.kits.beastmaster.on_attack_landed_beastmaster)(self, a0, a1)
    }
    #[inline]
    pub fn tick_beastmaster(&mut self) {
        (self.kits.beastmaster.tick_beastmaster)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_primal_roar: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `beastmaster::cast_primal_roar` invoked with stub KitCalls")
    },
    cast_summon_raptor: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `beastmaster::cast_summon_raptor` invoked with stub KitCalls")
    },
    cast_summon_razorback: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `beastmaster::cast_summon_razorback` invoked with stub KitCalls")
    },
    cast_summon_thunderhide: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `beastmaster::cast_summon_thunderhide` invoked with stub KitCalls")
    },
    cast_thunderhide_slam: |_: &mut World, _: Entity, _: Target| -> Option<bool> {
        panic!("kit call `beastmaster::cast_thunderhide_slam` invoked with stub KitCalls")
    },
    cast_wild_axes: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `beastmaster::cast_wild_axes` invoked with stub KitCalls")
    },
    clear_beastmaster_state: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `beastmaster::clear_beastmaster_state` invoked with stub KitCalls")
    },
    note_thunderhide_damage: |_: &mut World, _: &[Landed]| {
        panic!("kit call `beastmaster::note_thunderhide_damage` invoked with stub KitCalls")
    },
    on_attack_landed_beastmaster: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `beastmaster::on_attack_landed_beastmaster` invoked with stub KitCalls")
    },
    tick_beastmaster: |_: &mut World| {
        panic!("kit call `beastmaster::tick_beastmaster` invoked with stub KitCalls")
    },
};
