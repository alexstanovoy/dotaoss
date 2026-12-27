//! Generated `KitCalls` table and forwarders for `pudge`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_core::Ms;
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub burn_rotting: fn(&mut World, Entity, Option<Entity>, u8, u32),
    pub cast_meat_shield: fn(&mut World, CastCx) -> CastResult,
    pub dismember_bites: fn(&mut World, Entity, Entity, (usize, u32, Ms)),
    pub dismember_holds: fn(&mut World, Entity, Target) -> bool,
    pub dismember_lets_go: fn(&mut World, Entity, Target),
    pub dismember_takes_hold: fn(&mut World, CastCx) -> CastResult,
    pub eject_allies_of: fn(&mut World, Entity),
    pub eject_swallowed: fn(&mut World, Entity),
    pub feed_flesh_heaps: fn(&mut World, &crate::game::FallenBody, Option<Entity>),
    pub rot_goes_out: fn(&mut World, Entity),
    pub toggle_rot: fn(&mut World, CastCx) -> CastResult,
}

impl World {
    #[inline]
    pub fn burn_rotting(&mut self, a0: Entity, a1: Option<Entity>, a2: u8, a3: u32) {
        (self.kits.pudge.burn_rotting)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn cast_meat_shield(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pudge.cast_meat_shield)(self, a0)
    }
    #[inline]
    pub fn dismember_bites(&mut self, a0: Entity, a1: Entity, a2: (usize, u32, Ms)) {
        (self.kits.pudge.dismember_bites)(self, a0, a1, a2)
    }
    #[inline]
    pub fn dismember_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.pudge.dismember_holds)(self, a0, a1)
    }
    #[inline]
    pub fn dismember_lets_go(&mut self, a0: Entity, a1: Target) {
        (self.kits.pudge.dismember_lets_go)(self, a0, a1)
    }
    #[inline]
    pub fn dismember_takes_hold(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pudge.dismember_takes_hold)(self, a0)
    }
    #[inline]
    pub fn eject_allies_of(&mut self, a0: Entity) {
        (self.kits.pudge.eject_allies_of)(self, a0)
    }
    #[inline]
    pub fn eject_swallowed(&mut self, a0: Entity) {
        (self.kits.pudge.eject_swallowed)(self, a0)
    }
    #[inline]
    pub fn feed_flesh_heaps(&mut self, a0: &crate::game::FallenBody, a1: Option<Entity>) {
        (self.kits.pudge.feed_flesh_heaps)(self, a0, a1)
    }
    #[inline]
    pub fn rot_goes_out(&mut self, a0: Entity) {
        (self.kits.pudge.rot_goes_out)(self, a0)
    }
    #[inline]
    pub fn toggle_rot(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pudge.toggle_rot)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    burn_rotting: |_: &mut World, _: Entity, _: Option<Entity>, _: u8, _: u32| {
        panic!("kit call `pudge::burn_rotting` invoked with stub KitCalls")
    },
    cast_meat_shield: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pudge::cast_meat_shield` invoked with stub KitCalls")
    },
    dismember_bites: |_: &mut World, _: Entity, _: Entity, _: (usize, u32, Ms)| {
        panic!("kit call `pudge::dismember_bites` invoked with stub KitCalls")
    },
    dismember_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `pudge::dismember_holds` invoked with stub KitCalls")
    },
    dismember_lets_go: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `pudge::dismember_lets_go` invoked with stub KitCalls")
    },
    dismember_takes_hold: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pudge::dismember_takes_hold` invoked with stub KitCalls")
    },
    eject_allies_of: |_: &mut World, _: Entity| {
        panic!("kit call `pudge::eject_allies_of` invoked with stub KitCalls")
    },
    eject_swallowed: |_: &mut World, _: Entity| {
        panic!("kit call `pudge::eject_swallowed` invoked with stub KitCalls")
    },
    feed_flesh_heaps: |_: &mut World, _: &crate::game::FallenBody, _: Option<Entity>| {
        panic!("kit call `pudge::feed_flesh_heaps` invoked with stub KitCalls")
    },
    rot_goes_out: |_: &mut World, _: Entity| {
        panic!("kit call `pudge::rot_goes_out` invoked with stub KitCalls")
    },
    toggle_rot: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pudge::toggle_rot` invoked with stub KitCalls")
    },
};
