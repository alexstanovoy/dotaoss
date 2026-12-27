//! Generated `KitCalls` table and forwarders for `ember_spirit`.

use crate::game::{CastCx, CastResult, Entity, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_activate_fire_remnant: fn(&mut World, CastCx) -> CastResult,
    pub cast_fire_remnant: fn(&mut World, CastCx) -> CastResult,
    pub cast_flame_guard: fn(&mut World, CastCx) -> CastResult,
    pub cast_searing_chains: fn(&mut World, CastCx) -> CastResult,
    pub cast_sleight_of_fist: fn(&mut World, CastCx) -> CastResult,
    pub on_death_ember_spirit: fn(&mut World, Entity, Option<Entity>),
    pub teardown_ember_spirit: fn(&mut World, Entity, bool),
    pub tick_ember_spirit: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_activate_fire_remnant(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ember_spirit.cast_activate_fire_remnant)(self, a0)
    }
    #[inline]
    pub fn cast_fire_remnant(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ember_spirit.cast_fire_remnant)(self, a0)
    }
    #[inline]
    pub fn cast_flame_guard(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ember_spirit.cast_flame_guard)(self, a0)
    }
    #[inline]
    pub fn cast_searing_chains(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ember_spirit.cast_searing_chains)(self, a0)
    }
    #[inline]
    pub fn cast_sleight_of_fist(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ember_spirit.cast_sleight_of_fist)(self, a0)
    }
    #[inline]
    pub fn on_death_ember_spirit(&mut self, a0: Entity, a1: Option<Entity>) {
        (self.kits.ember_spirit.on_death_ember_spirit)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_ember_spirit(&mut self, a0: Entity, a1: bool) {
        (self.kits.ember_spirit.teardown_ember_spirit)(self, a0, a1)
    }
    #[inline]
    pub fn tick_ember_spirit(&mut self) {
        (self.kits.ember_spirit.tick_ember_spirit)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_activate_fire_remnant: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ember_spirit::cast_activate_fire_remnant` invoked with stub KitCalls")
    },
    cast_fire_remnant: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ember_spirit::cast_fire_remnant` invoked with stub KitCalls")
    },
    cast_flame_guard: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ember_spirit::cast_flame_guard` invoked with stub KitCalls")
    },
    cast_searing_chains: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ember_spirit::cast_searing_chains` invoked with stub KitCalls")
    },
    cast_sleight_of_fist: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ember_spirit::cast_sleight_of_fist` invoked with stub KitCalls")
    },
    on_death_ember_spirit: |_: &mut World, _: Entity, _: Option<Entity>| {
        panic!("kit call `ember_spirit::on_death_ember_spirit` invoked with stub KitCalls")
    },
    teardown_ember_spirit: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `ember_spirit::teardown_ember_spirit` invoked with stub KitCalls")
    },
    tick_ember_spirit: |_: &mut World| {
        panic!("kit call `ember_spirit::tick_ember_spirit` invoked with stub KitCalls")
    },
};
