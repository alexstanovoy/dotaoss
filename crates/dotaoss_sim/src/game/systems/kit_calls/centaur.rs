//! Generated `KitCalls` table and forwarders for `centaur`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, RemovalReason, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cancel_hoof_stomp_windup: fn(&mut World, Entity),
    pub cast_centaur_mount: fn(&mut World, CastCx) -> CastResult,
    pub cast_double_edge: fn(&mut World, CastCx) -> CastResult,
    pub cast_hoof_stomp: fn(&mut World, CastCx) -> CastResult,
    pub cast_stampede: fn(&mut World, CastCx) -> CastResult,
    pub cast_work_horse: fn(&mut World, CastCx) -> CastResult,
    pub on_centaur_modifier_removed: fn(&mut World, Entity, &crate::game::Modifier, RemovalReason),
    pub retaliation: fn(&mut World, Entity, Entity) -> Option<crate::game::Retaliation>,
    pub teardown_centaur: fn(&mut World, Entity, bool),
    pub tick_centaur: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cancel_hoof_stomp_windup(&mut self, a0: Entity) {
        (self.kits.centaur.cancel_hoof_stomp_windup)(self, a0)
    }
    #[inline]
    pub fn cast_centaur_mount(&mut self, a0: CastCx) -> CastResult {
        (self.kits.centaur.cast_centaur_mount)(self, a0)
    }
    #[inline]
    pub fn cast_double_edge(&mut self, a0: CastCx) -> CastResult {
        (self.kits.centaur.cast_double_edge)(self, a0)
    }
    #[inline]
    pub fn cast_hoof_stomp(&mut self, a0: CastCx) -> CastResult {
        (self.kits.centaur.cast_hoof_stomp)(self, a0)
    }
    #[inline]
    pub fn cast_stampede(&mut self, a0: CastCx) -> CastResult {
        (self.kits.centaur.cast_stampede)(self, a0)
    }
    #[inline]
    pub fn cast_work_horse(&mut self, a0: CastCx) -> CastResult {
        (self.kits.centaur.cast_work_horse)(self, a0)
    }
    #[inline]
    pub fn on_centaur_modifier_removed(
        &mut self,
        a0: Entity,
        a1: &crate::game::Modifier,
        a2: RemovalReason,
    ) {
        (self.kits.centaur.on_centaur_modifier_removed)(self, a0, a1, a2)
    }
    #[inline]
    pub fn retaliation(&mut self, a0: Entity, a1: Entity) -> Option<crate::game::Retaliation> {
        (self.kits.centaur.retaliation)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_centaur(&mut self, a0: Entity, a1: bool) {
        (self.kits.centaur.teardown_centaur)(self, a0, a1)
    }
    #[inline]
    pub fn tick_centaur(&mut self) {
        (self.kits.centaur.tick_centaur)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cancel_hoof_stomp_windup: |_: &mut World, _: Entity| {
        panic!("kit call `centaur::cancel_hoof_stomp_windup` invoked with stub KitCalls")
    },
    cast_centaur_mount: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `centaur::cast_centaur_mount` invoked with stub KitCalls")
    },
    cast_double_edge: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `centaur::cast_double_edge` invoked with stub KitCalls")
    },
    cast_hoof_stomp: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `centaur::cast_hoof_stomp` invoked with stub KitCalls")
    },
    cast_stampede: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `centaur::cast_stampede` invoked with stub KitCalls")
    },
    cast_work_horse: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `centaur::cast_work_horse` invoked with stub KitCalls")
    },
    on_centaur_modifier_removed: |_: &mut World,
                                  _: Entity,
                                  _: &crate::game::Modifier,
                                  _: RemovalReason| {
        panic!("kit call `centaur::on_centaur_modifier_removed` invoked with stub KitCalls")
    },
    retaliation: |_: &mut World, _: Entity, _: Entity| -> Option<crate::game::Retaliation> {
        panic!("kit call `centaur::retaliation` invoked with stub KitCalls")
    },
    teardown_centaur: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `centaur::teardown_centaur` invoked with stub KitCalls")
    },
    tick_centaur: |_: &mut World| {
        panic!("kit call `centaur::tick_centaur` invoked with stub KitCalls")
    },
};
