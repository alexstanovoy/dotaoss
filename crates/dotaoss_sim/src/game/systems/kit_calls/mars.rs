//! Generated `KitCalls` table and forwarders for `mars`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::Vec2;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub block_arena_projectiles: fn(&mut World),
    pub cast_arena_of_blood: fn(&mut World, CastCx) -> CastResult,
    pub cast_gods_rebuke: fn(&mut World, CastCx) -> CastResult,
    pub cast_mars_spear: fn(&mut World, CastCx) -> CastResult,
    pub enforce_arena_of_blood: fn(&mut World),
    pub on_unit_death_mars: fn(&mut World, &crate::game::FallenBody),
    pub release_from_arenas: fn(&mut World, Entity, Vec2),
    pub teardown_mars: fn(&mut World, Entity, bool),
    pub tick_mars: fn(&mut World),
    pub toggle_bulwark: fn(&mut World, CastCx) -> CastResult,
    pub try_bulwark_redirect: fn(&mut World, Entity, Entity) -> Entity,
}

impl World {
    #[inline]
    pub fn block_arena_projectiles(&mut self) {
        (self.kits.mars.block_arena_projectiles)(self)
    }
    #[inline]
    pub fn cast_arena_of_blood(&mut self, a0: CastCx) -> CastResult {
        (self.kits.mars.cast_arena_of_blood)(self, a0)
    }
    #[inline]
    pub fn cast_gods_rebuke(&mut self, a0: CastCx) -> CastResult {
        (self.kits.mars.cast_gods_rebuke)(self, a0)
    }
    #[inline]
    pub fn cast_mars_spear(&mut self, a0: CastCx) -> CastResult {
        (self.kits.mars.cast_mars_spear)(self, a0)
    }
    #[inline]
    pub fn enforce_arena_of_blood(&mut self) {
        (self.kits.mars.enforce_arena_of_blood)(self)
    }
    #[inline]
    pub fn on_unit_death_mars(&mut self, a0: &crate::game::FallenBody) {
        (self.kits.mars.on_unit_death_mars)(self, a0)
    }
    #[inline]
    pub fn release_from_arenas(&mut self, a0: Entity, a1: Vec2) {
        (self.kits.mars.release_from_arenas)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_mars(&mut self, a0: Entity, a1: bool) {
        (self.kits.mars.teardown_mars)(self, a0, a1)
    }
    #[inline]
    pub fn tick_mars(&mut self) {
        (self.kits.mars.tick_mars)(self)
    }
    #[inline]
    pub fn toggle_bulwark(&mut self, a0: CastCx) -> CastResult {
        (self.kits.mars.toggle_bulwark)(self, a0)
    }
    #[inline]
    pub fn try_bulwark_redirect(&mut self, a0: Entity, a1: Entity) -> Entity {
        (self.kits.mars.try_bulwark_redirect)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    block_arena_projectiles: |_: &mut World| {
        panic!("kit call `mars::block_arena_projectiles` invoked with stub KitCalls")
    },
    cast_arena_of_blood: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `mars::cast_arena_of_blood` invoked with stub KitCalls")
    },
    cast_gods_rebuke: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `mars::cast_gods_rebuke` invoked with stub KitCalls")
    },
    cast_mars_spear: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `mars::cast_mars_spear` invoked with stub KitCalls")
    },
    enforce_arena_of_blood: |_: &mut World| {
        panic!("kit call `mars::enforce_arena_of_blood` invoked with stub KitCalls")
    },
    on_unit_death_mars: |_: &mut World, _: &crate::game::FallenBody| {
        panic!("kit call `mars::on_unit_death_mars` invoked with stub KitCalls")
    },
    release_from_arenas: |_: &mut World, _: Entity, _: Vec2| {
        panic!("kit call `mars::release_from_arenas` invoked with stub KitCalls")
    },
    teardown_mars: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `mars::teardown_mars` invoked with stub KitCalls")
    },
    tick_mars: |_: &mut World| panic!("kit call `mars::tick_mars` invoked with stub KitCalls"),
    toggle_bulwark: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `mars::toggle_bulwark` invoked with stub KitCalls")
    },
    try_bulwark_redirect: |_: &mut World, _: Entity, _: Entity| -> Entity {
        panic!("kit call `mars::try_bulwark_redirect` invoked with stub KitCalls")
    },
};
