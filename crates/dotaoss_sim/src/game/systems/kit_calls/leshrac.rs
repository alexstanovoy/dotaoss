//! Generated `KitCalls` table and forwarders for `leshrac`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::Vec2;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_diabolic_edict: fn(&mut World, CastCx) -> CastResult,
    pub cast_nihilism: fn(&mut World, CastCx) -> CastResult,
    pub cast_split_earth: fn(&mut World, CastCx) -> CastResult,
    pub land_split_earth: fn(&mut World, Entity, Vec2, i32, i32, u32),
    pub on_blocked_lightning_storm: fn(&mut World, CastCx),
    pub on_cast_lightning_storm: fn(&mut World, CastCx) -> CastResult,
    pub teardown_leshrac: fn(&mut World, Entity, bool),
    pub tick_leshrac: fn(&mut World),
    pub toggle_pulse_nova: fn(&mut World, CastCx) -> CastResult,
}

impl World {
    #[inline]
    pub fn cast_diabolic_edict(&mut self, a0: CastCx) -> CastResult {
        (self.kits.leshrac.cast_diabolic_edict)(self, a0)
    }
    #[inline]
    pub fn cast_nihilism(&mut self, a0: CastCx) -> CastResult {
        (self.kits.leshrac.cast_nihilism)(self, a0)
    }
    #[inline]
    pub fn cast_split_earth(&mut self, a0: CastCx) -> CastResult {
        (self.kits.leshrac.cast_split_earth)(self, a0)
    }
    #[inline]
    pub fn land_split_earth(&mut self, a0: Entity, a1: Vec2, a2: i32, a3: i32, a4: u32) {
        (self.kits.leshrac.land_split_earth)(self, a0, a1, a2, a3, a4)
    }
    #[inline]
    pub fn on_blocked_lightning_storm(&mut self, a0: CastCx) {
        (self.kits.leshrac.on_blocked_lightning_storm)(self, a0)
    }
    #[inline]
    pub fn on_cast_lightning_storm(&mut self, a0: CastCx) -> CastResult {
        (self.kits.leshrac.on_cast_lightning_storm)(self, a0)
    }
    #[inline]
    pub fn teardown_leshrac(&mut self, a0: Entity, a1: bool) {
        (self.kits.leshrac.teardown_leshrac)(self, a0, a1)
    }
    #[inline]
    pub fn tick_leshrac(&mut self) {
        (self.kits.leshrac.tick_leshrac)(self)
    }
    #[inline]
    pub fn toggle_pulse_nova(&mut self, a0: CastCx) -> CastResult {
        (self.kits.leshrac.toggle_pulse_nova)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_diabolic_edict: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `leshrac::cast_diabolic_edict` invoked with stub KitCalls")
    },
    cast_nihilism: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `leshrac::cast_nihilism` invoked with stub KitCalls")
    },
    cast_split_earth: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `leshrac::cast_split_earth` invoked with stub KitCalls")
    },
    land_split_earth: |_: &mut World, _: Entity, _: Vec2, _: i32, _: i32, _: u32| {
        panic!("kit call `leshrac::land_split_earth` invoked with stub KitCalls")
    },
    on_blocked_lightning_storm: |_: &mut World, _: CastCx| {
        panic!("kit call `leshrac::on_blocked_lightning_storm` invoked with stub KitCalls")
    },
    on_cast_lightning_storm: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `leshrac::on_cast_lightning_storm` invoked with stub KitCalls")
    },
    teardown_leshrac: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `leshrac::teardown_leshrac` invoked with stub KitCalls")
    },
    tick_leshrac: |_: &mut World| {
        panic!("kit call `leshrac::tick_leshrac` invoked with stub KitCalls")
    },
    toggle_pulse_nova: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `leshrac::toggle_pulse_nova` invoked with stub KitCalls")
    },
};
