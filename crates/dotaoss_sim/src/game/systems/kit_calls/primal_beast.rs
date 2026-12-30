//! Generated `KitCalls` table and forwarders for `primal_beast`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_onslaught: fn(&mut World, CastCx) -> CastResult,
    pub cast_onslaught_release: fn(&mut World, CastCx) -> CastResult,
    pub cast_rock_throw: fn(&mut World, CastCx) -> CastResult,
    pub cast_trample: fn(&mut World, CastCx) -> CastResult,
    pub cast_uproar: fn(&mut World, CastCx) -> CastResult,
    pub on_damage_primal_beast: fn(&mut World, &[crate::game::Landed]),
    pub pulverize_complete: fn(&mut World, Entity, Target),
    pub pulverize_during: fn(&mut World, Entity, Target) -> bool,
    pub pulverize_end: fn(&mut World, Entity, Target),
    pub pulverize_start: fn(&mut World, CastCx) -> CastResult,
    pub teardown_primal_beast: fn(&mut World, Entity, bool),
    pub tick_primal_beast: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_onslaught(&mut self, a0: CastCx) -> CastResult {
        (self.kits.primal_beast.cast_onslaught)(self, a0)
    }
    #[inline]
    pub fn cast_onslaught_release(&mut self, a0: CastCx) -> CastResult {
        (self.kits.primal_beast.cast_onslaught_release)(self, a0)
    }
    #[inline]
    pub fn cast_rock_throw(&mut self, a0: CastCx) -> CastResult {
        (self.kits.primal_beast.cast_rock_throw)(self, a0)
    }
    #[inline]
    pub fn cast_trample(&mut self, a0: CastCx) -> CastResult {
        (self.kits.primal_beast.cast_trample)(self, a0)
    }
    #[inline]
    pub fn cast_uproar(&mut self, a0: CastCx) -> CastResult {
        (self.kits.primal_beast.cast_uproar)(self, a0)
    }
    #[inline]
    pub fn on_damage_primal_beast(&mut self, a0: &[crate::game::Landed]) {
        (self.kits.primal_beast.on_damage_primal_beast)(self, a0)
    }
    #[inline]
    pub fn pulverize_complete(&mut self, a0: Entity, a1: Target) {
        (self.kits.primal_beast.pulverize_complete)(self, a0, a1)
    }
    #[inline]
    pub fn pulverize_during(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.primal_beast.pulverize_during)(self, a0, a1)
    }
    #[inline]
    pub fn pulverize_end(&mut self, a0: Entity, a1: Target) {
        (self.kits.primal_beast.pulverize_end)(self, a0, a1)
    }
    #[inline]
    pub fn pulverize_start(&mut self, a0: CastCx) -> CastResult {
        (self.kits.primal_beast.pulverize_start)(self, a0)
    }
    #[inline]
    pub fn teardown_primal_beast(&mut self, a0: Entity, a1: bool) {
        (self.kits.primal_beast.teardown_primal_beast)(self, a0, a1)
    }
    #[inline]
    pub fn tick_primal_beast(&mut self) {
        (self.kits.primal_beast.tick_primal_beast)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_onslaught: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `primal_beast::cast_onslaught` invoked with stub KitCalls")
    },
    cast_onslaught_release: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `primal_beast::cast_onslaught_release` invoked with stub KitCalls")
    },
    cast_rock_throw: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `primal_beast::cast_rock_throw` invoked with stub KitCalls")
    },
    cast_trample: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `primal_beast::cast_trample` invoked with stub KitCalls")
    },
    cast_uproar: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `primal_beast::cast_uproar` invoked with stub KitCalls")
    },
    on_damage_primal_beast: |_: &mut World, _: &[crate::game::Landed]| {
        panic!("kit call `primal_beast::on_damage_primal_beast` invoked with stub KitCalls")
    },
    pulverize_complete: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `primal_beast::pulverize_complete` invoked with stub KitCalls")
    },
    pulverize_during: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `primal_beast::pulverize_during` invoked with stub KitCalls")
    },
    pulverize_end: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `primal_beast::pulverize_end` invoked with stub KitCalls")
    },
    pulverize_start: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `primal_beast::pulverize_start` invoked with stub KitCalls")
    },
    teardown_primal_beast: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `primal_beast::teardown_primal_beast` invoked with stub KitCalls")
    },
    tick_primal_beast: |_: &mut World| {
        panic!("kit call `primal_beast::tick_primal_beast` invoked with stub KitCalls")
    },
};
