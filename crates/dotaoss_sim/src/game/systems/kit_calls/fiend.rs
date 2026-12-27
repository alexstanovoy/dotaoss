//! Generated `KitCalls` table and forwarders for `fiend`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_requiem: fn(&mut World, CastCx) -> CastResult,
    pub cast_shadowraze: fn(&mut World, CastCx) -> CastResult,
    pub feed_souls: fn(&mut World, Entity, Option<Entity>),
    pub let_souls_go: fn(&mut World, Entity),
    pub requiem_on_death: fn(&mut World, Entity),
    pub set_souls: fn(&mut World, Entity, u32),
    pub soul_cap: fn(&World, Entity) -> u32,
    pub souls_of: fn(&World, Entity) -> u32,
    pub tick_requiem_lines: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_requiem(&mut self, a0: CastCx) -> CastResult {
        (self.kits.fiend.cast_requiem)(self, a0)
    }
    #[inline]
    pub fn cast_shadowraze(&mut self, a0: CastCx) -> CastResult {
        (self.kits.fiend.cast_shadowraze)(self, a0)
    }
    #[inline]
    pub fn feed_souls(&mut self, a0: Entity, a1: Option<Entity>) {
        (self.kits.fiend.feed_souls)(self, a0, a1)
    }
    #[inline]
    pub fn let_souls_go(&mut self, a0: Entity) {
        (self.kits.fiend.let_souls_go)(self, a0)
    }
    #[inline]
    pub fn requiem_on_death(&mut self, a0: Entity) {
        (self.kits.fiend.requiem_on_death)(self, a0)
    }
    #[inline]
    pub fn set_souls(&mut self, a0: Entity, a1: u32) {
        (self.kits.fiend.set_souls)(self, a0, a1)
    }
    #[inline]
    pub fn soul_cap(&self, a0: Entity) -> u32 {
        (self.kits.fiend.soul_cap)(self, a0)
    }
    #[inline]
    pub fn souls_of(&self, a0: Entity) -> u32 {
        (self.kits.fiend.souls_of)(self, a0)
    }
    #[inline]
    pub fn tick_requiem_lines(&mut self) {
        (self.kits.fiend.tick_requiem_lines)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_requiem: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `fiend::cast_requiem` invoked with stub KitCalls")
    },
    cast_shadowraze: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `fiend::cast_shadowraze` invoked with stub KitCalls")
    },
    feed_souls: |_: &mut World, _: Entity, _: Option<Entity>| {
        panic!("kit call `fiend::feed_souls` invoked with stub KitCalls")
    },
    let_souls_go: |_: &mut World, _: Entity| {
        panic!("kit call `fiend::let_souls_go` invoked with stub KitCalls")
    },
    requiem_on_death: |_: &mut World, _: Entity| {
        panic!("kit call `fiend::requiem_on_death` invoked with stub KitCalls")
    },
    set_souls: |_: &mut World, _: Entity, _: u32| {
        panic!("kit call `fiend::set_souls` invoked with stub KitCalls")
    },
    soul_cap: |_: &World, _: Entity| -> u32 {
        panic!("kit call `fiend::soul_cap` invoked with stub KitCalls")
    },
    souls_of: |_: &World, _: Entity| -> u32 {
        panic!("kit call `fiend::souls_of` invoked with stub KitCalls")
    },
    tick_requiem_lines: |_: &mut World| {
        panic!("kit call `fiend::tick_requiem_lines` invoked with stub KitCalls")
    },
};
