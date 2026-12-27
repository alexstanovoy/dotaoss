//! Generated `KitCalls` table and forwarders for `omniknight`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, HitEffect, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_guardian_angel: fn(&mut World, CastCx) -> CastResult,
    pub cast_hammer_of_purity: fn(&mut World, CastCx) -> CastResult,
    pub cast_purification: fn(&mut World, CastCx) -> CastResult,
    pub cast_repel: fn(&mut World, CastCx) -> CastResult,
    pub maybe_consume_hammer_of_purity: fn(&mut World, Entity, Entity) -> HitEffect,
    pub on_attack_landed_omniknight: fn(&mut World, &Landed, Option<i32>),
    pub teardown_omniknight: fn(&mut World, Entity, bool),
    pub tick_omniknight: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_guardian_angel(&mut self, a0: CastCx) -> CastResult {
        (self.kits.omniknight.cast_guardian_angel)(self, a0)
    }
    #[inline]
    pub fn cast_hammer_of_purity(&mut self, a0: CastCx) -> CastResult {
        (self.kits.omniknight.cast_hammer_of_purity)(self, a0)
    }
    #[inline]
    pub fn cast_purification(&mut self, a0: CastCx) -> CastResult {
        (self.kits.omniknight.cast_purification)(self, a0)
    }
    #[inline]
    pub fn cast_repel(&mut self, a0: CastCx) -> CastResult {
        (self.kits.omniknight.cast_repel)(self, a0)
    }
    #[inline]
    pub fn maybe_consume_hammer_of_purity(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.omniknight.maybe_consume_hammer_of_purity)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_omniknight(&mut self, a0: &Landed, a1: Option<i32>) {
        (self.kits.omniknight.on_attack_landed_omniknight)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_omniknight(&mut self, a0: Entity, a1: bool) {
        (self.kits.omniknight.teardown_omniknight)(self, a0, a1)
    }
    #[inline]
    pub fn tick_omniknight(&mut self) {
        (self.kits.omniknight.tick_omniknight)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_guardian_angel: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `omniknight::cast_guardian_angel` invoked with stub KitCalls")
    },
    cast_hammer_of_purity: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `omniknight::cast_hammer_of_purity` invoked with stub KitCalls")
    },
    cast_purification: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `omniknight::cast_purification` invoked with stub KitCalls")
    },
    cast_repel: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `omniknight::cast_repel` invoked with stub KitCalls")
    },
    maybe_consume_hammer_of_purity: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!("kit call `omniknight::maybe_consume_hammer_of_purity` invoked with stub KitCalls")
    },
    on_attack_landed_omniknight: |_: &mut World, _: &Landed, _: Option<i32>| {
        panic!("kit call `omniknight::on_attack_landed_omniknight` invoked with stub KitCalls")
    },
    teardown_omniknight: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `omniknight::teardown_omniknight` invoked with stub KitCalls")
    },
    tick_omniknight: |_: &mut World| {
        panic!("kit call `omniknight::tick_omniknight` invoked with stub KitCalls")
    },
};
