//! Generated `KitCalls` table and forwarders for `shredder`.

use crate::game::{CastCx, CastResult, Entity, RemovalReason, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_chakram: fn(&mut World, CastCx) -> CastResult,
    pub cast_flamethrower: fn(&mut World, CastCx) -> CastResult,
    pub cast_reactive_armor: fn(&mut World, CastCx) -> CastResult,
    pub cast_return_chakram: fn(&mut World, CastCx) -> CastResult,
    pub cast_timber_chain: fn(&mut World, CastCx) -> CastResult,
    pub cast_whirling_death: fn(&mut World, CastCx) -> CastResult,
    pub finish_reactive_bomb: fn(&mut World, Entity, dotaoss_core::Damage, RemovalReason),
    pub on_attack_resolved_shredder: fn(&mut World, Entity, Entity),
    pub on_trees_felled_shredder: fn(&mut World, Entity, usize),
    pub teardown_shredder: fn(&mut World, Entity, bool),
    pub tick_shredder: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_chakram(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shredder.cast_chakram)(self, a0)
    }
    #[inline]
    pub fn cast_flamethrower(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shredder.cast_flamethrower)(self, a0)
    }
    #[inline]
    pub fn cast_reactive_armor(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shredder.cast_reactive_armor)(self, a0)
    }
    #[inline]
    pub fn cast_return_chakram(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shredder.cast_return_chakram)(self, a0)
    }
    #[inline]
    pub fn cast_timber_chain(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shredder.cast_timber_chain)(self, a0)
    }
    #[inline]
    pub fn cast_whirling_death(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shredder.cast_whirling_death)(self, a0)
    }
    #[inline]
    pub fn finish_reactive_bomb(
        &mut self,
        a0: Entity,
        a1: dotaoss_core::Damage,
        a2: RemovalReason,
    ) {
        (self.kits.shredder.finish_reactive_bomb)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_attack_resolved_shredder(&mut self, a0: Entity, a1: Entity) {
        (self.kits.shredder.on_attack_resolved_shredder)(self, a0, a1)
    }
    #[inline]
    pub fn on_trees_felled_shredder(&mut self, a0: Entity, a1: usize) {
        (self.kits.shredder.on_trees_felled_shredder)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_shredder(&mut self, a0: Entity, a1: bool) {
        (self.kits.shredder.teardown_shredder)(self, a0, a1)
    }
    #[inline]
    pub fn tick_shredder(&mut self) {
        (self.kits.shredder.tick_shredder)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_chakram: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shredder::cast_chakram` invoked with stub KitCalls")
    },
    cast_flamethrower: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shredder::cast_flamethrower` invoked with stub KitCalls")
    },
    cast_reactive_armor: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shredder::cast_reactive_armor` invoked with stub KitCalls")
    },
    cast_return_chakram: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shredder::cast_return_chakram` invoked with stub KitCalls")
    },
    cast_timber_chain: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shredder::cast_timber_chain` invoked with stub KitCalls")
    },
    cast_whirling_death: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shredder::cast_whirling_death` invoked with stub KitCalls")
    },
    finish_reactive_bomb: |_: &mut World, _: Entity, _: dotaoss_core::Damage, _: RemovalReason| {
        panic!("kit call `shredder::finish_reactive_bomb` invoked with stub KitCalls")
    },
    on_attack_resolved_shredder: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `shredder::on_attack_resolved_shredder` invoked with stub KitCalls")
    },
    on_trees_felled_shredder: |_: &mut World, _: Entity, _: usize| {
        panic!("kit call `shredder::on_trees_felled_shredder` invoked with stub KitCalls")
    },
    teardown_shredder: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `shredder::teardown_shredder` invoked with stub KitCalls")
    },
    tick_shredder: |_: &mut World| {
        panic!("kit call `shredder::tick_shredder` invoked with stub KitCalls")
    },
};
