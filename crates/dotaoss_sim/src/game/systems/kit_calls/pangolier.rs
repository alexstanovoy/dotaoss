//! Generated `KitCalls` table and forwarders for `pangolier`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::AbilityId as Ab;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_gyroshell: fn(&mut World, CastCx) -> CastResult,
    pub cast_gyroshell_stop: fn(&mut World, CastCx) -> CastResult,
    pub cast_rollup: fn(&mut World, CastCx) -> CastResult,
    pub cast_rollup_stop: fn(&mut World, CastCx) -> CastResult,
    pub cast_shield_crash: fn(&mut World, CastCx) -> CastResult,
    pub cast_swashbuckle: fn(&mut World, CastCx) -> CastResult,
    pub finish_pangolier_slot_cast: fn(&mut World, Entity, Ab),
    pub is_pangolier_rolled_up: fn(&World, Entity) -> bool,
    pub is_pangolier_rolling: fn(&World, Entity) -> bool,
    pub on_damage_pangolier: fn(&mut World, &[Landed]),
    pub teardown_pangolier: fn(&mut World, Entity, bool),
    pub tick_pangolier: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_gyroshell(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pangolier.cast_gyroshell)(self, a0)
    }
    #[inline]
    pub fn cast_gyroshell_stop(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pangolier.cast_gyroshell_stop)(self, a0)
    }
    #[inline]
    pub fn cast_rollup(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pangolier.cast_rollup)(self, a0)
    }
    #[inline]
    pub fn cast_rollup_stop(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pangolier.cast_rollup_stop)(self, a0)
    }
    #[inline]
    pub fn cast_shield_crash(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pangolier.cast_shield_crash)(self, a0)
    }
    #[inline]
    pub fn cast_swashbuckle(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pangolier.cast_swashbuckle)(self, a0)
    }
    #[inline]
    pub fn finish_pangolier_slot_cast(&mut self, a0: Entity, a1: Ab) {
        (self.kits.pangolier.finish_pangolier_slot_cast)(self, a0, a1)
    }
    #[inline]
    pub fn is_pangolier_rolled_up(&self, a0: Entity) -> bool {
        (self.kits.pangolier.is_pangolier_rolled_up)(self, a0)
    }
    #[inline]
    pub fn is_pangolier_rolling(&self, a0: Entity) -> bool {
        (self.kits.pangolier.is_pangolier_rolling)(self, a0)
    }
    #[inline]
    pub fn on_damage_pangolier(&mut self, a0: &[Landed]) {
        (self.kits.pangolier.on_damage_pangolier)(self, a0)
    }
    #[inline]
    pub fn teardown_pangolier(&mut self, a0: Entity, a1: bool) {
        (self.kits.pangolier.teardown_pangolier)(self, a0, a1)
    }
    #[inline]
    pub fn tick_pangolier(&mut self) {
        (self.kits.pangolier.tick_pangolier)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_gyroshell: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pangolier::cast_gyroshell` invoked with stub KitCalls")
    },
    cast_gyroshell_stop: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pangolier::cast_gyroshell_stop` invoked with stub KitCalls")
    },
    cast_rollup: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pangolier::cast_rollup` invoked with stub KitCalls")
    },
    cast_rollup_stop: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pangolier::cast_rollup_stop` invoked with stub KitCalls")
    },
    cast_shield_crash: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pangolier::cast_shield_crash` invoked with stub KitCalls")
    },
    cast_swashbuckle: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pangolier::cast_swashbuckle` invoked with stub KitCalls")
    },
    finish_pangolier_slot_cast: |_: &mut World, _: Entity, _: Ab| {
        panic!("kit call `pangolier::finish_pangolier_slot_cast` invoked with stub KitCalls")
    },
    is_pangolier_rolled_up: |_: &World, _: Entity| -> bool {
        panic!("kit call `pangolier::is_pangolier_rolled_up` invoked with stub KitCalls")
    },
    is_pangolier_rolling: |_: &World, _: Entity| -> bool {
        panic!("kit call `pangolier::is_pangolier_rolling` invoked with stub KitCalls")
    },
    on_damage_pangolier: |_: &mut World, _: &[Landed]| {
        panic!("kit call `pangolier::on_damage_pangolier` invoked with stub KitCalls")
    },
    teardown_pangolier: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `pangolier::teardown_pangolier` invoked with stub KitCalls")
    },
    tick_pangolier: |_: &mut World| {
        panic!("kit call `pangolier::tick_pangolier` invoked with stub KitCalls")
    },
};
