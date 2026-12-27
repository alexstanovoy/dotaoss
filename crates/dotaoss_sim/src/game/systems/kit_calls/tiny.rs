//! Generated `KitCalls` table and forwarders for `tiny`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_tiny_avalanche: fn(&mut World, CastCx) -> CastResult,
    pub cast_tiny_toss: fn(&mut World, CastCx) -> CastResult,
    pub cast_tiny_toss_tree: fn(&mut World, CastCx) -> CastResult,
    pub cast_tiny_tree_grab: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_tiny: fn(&mut World, Entity, &Landed),
    pub teardown_tiny: fn(&mut World, Entity, bool),
    pub tick_tiny: fn(&mut World),
    pub tiny_tree_channel_begins: fn(&mut World, CastCx) -> CastResult,
    pub tiny_tree_channel_ends: fn(&mut World, Entity, Target),
    pub tiny_tree_channel_holds: fn(&mut World, Entity, Target) -> bool,
}

impl World {
    #[inline]
    pub fn cast_tiny_avalanche(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tiny.cast_tiny_avalanche)(self, a0)
    }
    #[inline]
    pub fn cast_tiny_toss(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tiny.cast_tiny_toss)(self, a0)
    }
    #[inline]
    pub fn cast_tiny_toss_tree(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tiny.cast_tiny_toss_tree)(self, a0)
    }
    #[inline]
    pub fn cast_tiny_tree_grab(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tiny.cast_tiny_tree_grab)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_tiny(&mut self, a0: Entity, a1: &Landed) {
        (self.kits.tiny.on_attack_landed_tiny)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_tiny(&mut self, a0: Entity, a1: bool) {
        (self.kits.tiny.teardown_tiny)(self, a0, a1)
    }
    #[inline]
    pub fn tick_tiny(&mut self) {
        (self.kits.tiny.tick_tiny)(self)
    }
    #[inline]
    pub fn tiny_tree_channel_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tiny.tiny_tree_channel_begins)(self, a0)
    }
    #[inline]
    pub fn tiny_tree_channel_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.tiny.tiny_tree_channel_ends)(self, a0, a1)
    }
    #[inline]
    pub fn tiny_tree_channel_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.tiny.tiny_tree_channel_holds)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_tiny_avalanche: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tiny::cast_tiny_avalanche` invoked with stub KitCalls")
    },
    cast_tiny_toss: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tiny::cast_tiny_toss` invoked with stub KitCalls")
    },
    cast_tiny_toss_tree: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tiny::cast_tiny_toss_tree` invoked with stub KitCalls")
    },
    cast_tiny_tree_grab: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tiny::cast_tiny_tree_grab` invoked with stub KitCalls")
    },
    on_attack_landed_tiny: |_: &mut World, _: Entity, _: &Landed| {
        panic!("kit call `tiny::on_attack_landed_tiny` invoked with stub KitCalls")
    },
    teardown_tiny: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `tiny::teardown_tiny` invoked with stub KitCalls")
    },
    tick_tiny: |_: &mut World| panic!("kit call `tiny::tick_tiny` invoked with stub KitCalls"),
    tiny_tree_channel_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tiny::tiny_tree_channel_begins` invoked with stub KitCalls")
    },
    tiny_tree_channel_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `tiny::tiny_tree_channel_ends` invoked with stub KitCalls")
    },
    tiny_tree_channel_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `tiny::tiny_tree_channel_holds` invoked with stub KitCalls")
    },
};
