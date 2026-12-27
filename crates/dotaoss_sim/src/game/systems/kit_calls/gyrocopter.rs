//! Generated `KitCalls` table and forwarders for `gyrocopter`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, Stats, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_call_down: fn(&mut World, CastCx) -> CastResult,
    pub cast_flak_cannon: fn(&mut World, CastCx) -> CastResult,
    pub cast_homing_missile: fn(&mut World, CastCx) -> CastResult,
    pub cast_rocket_barrage: fn(&mut World, CastCx) -> CastResult,
    pub clear_homing_marker: fn(&mut World, Entity, Entity),
    pub on_damage_gyrocopter: fn(&mut World, &[Landed]),
    pub tick_gyrocopter: fn(&mut World),
    pub tick_rocket_barrage: fn(&mut World, Entity, u32, i32),
    pub trigger_flak_cannon: fn(&mut World, Entity, Entity, i32, &Stats),
}

impl World {
    #[inline]
    pub fn cast_call_down(&mut self, a0: CastCx) -> CastResult {
        (self.kits.gyrocopter.cast_call_down)(self, a0)
    }
    #[inline]
    pub fn cast_flak_cannon(&mut self, a0: CastCx) -> CastResult {
        (self.kits.gyrocopter.cast_flak_cannon)(self, a0)
    }
    #[inline]
    pub fn cast_homing_missile(&mut self, a0: CastCx) -> CastResult {
        (self.kits.gyrocopter.cast_homing_missile)(self, a0)
    }
    #[inline]
    pub fn cast_rocket_barrage(&mut self, a0: CastCx) -> CastResult {
        (self.kits.gyrocopter.cast_rocket_barrage)(self, a0)
    }
    #[inline]
    pub fn clear_homing_marker(&mut self, a0: Entity, a1: Entity) {
        (self.kits.gyrocopter.clear_homing_marker)(self, a0, a1)
    }
    #[inline]
    pub fn on_damage_gyrocopter(&mut self, a0: &[Landed]) {
        (self.kits.gyrocopter.on_damage_gyrocopter)(self, a0)
    }
    #[inline]
    pub fn tick_gyrocopter(&mut self) {
        (self.kits.gyrocopter.tick_gyrocopter)(self)
    }
    #[inline]
    pub fn tick_rocket_barrage(&mut self, a0: Entity, a1: u32, a2: i32) {
        (self.kits.gyrocopter.tick_rocket_barrage)(self, a0, a1, a2)
    }
    #[inline]
    pub fn trigger_flak_cannon(&mut self, a0: Entity, a1: Entity, a2: i32, a3: &Stats) {
        (self.kits.gyrocopter.trigger_flak_cannon)(self, a0, a1, a2, a3)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_call_down: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `gyrocopter::cast_call_down` invoked with stub KitCalls")
    },
    cast_flak_cannon: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `gyrocopter::cast_flak_cannon` invoked with stub KitCalls")
    },
    cast_homing_missile: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `gyrocopter::cast_homing_missile` invoked with stub KitCalls")
    },
    cast_rocket_barrage: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `gyrocopter::cast_rocket_barrage` invoked with stub KitCalls")
    },
    clear_homing_marker: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `gyrocopter::clear_homing_marker` invoked with stub KitCalls")
    },
    on_damage_gyrocopter: |_: &mut World, _: &[Landed]| {
        panic!("kit call `gyrocopter::on_damage_gyrocopter` invoked with stub KitCalls")
    },
    tick_gyrocopter: |_: &mut World| {
        panic!("kit call `gyrocopter::tick_gyrocopter` invoked with stub KitCalls")
    },
    tick_rocket_barrage: |_: &mut World, _: Entity, _: u32, _: i32| {
        panic!("kit call `gyrocopter::tick_rocket_barrage` invoked with stub KitCalls")
    },
    trigger_flak_cannon: |_: &mut World, _: Entity, _: Entity, _: i32, _: &Stats| {
        panic!("kit call `gyrocopter::trigger_flak_cannon` invoked with stub KitCalls")
    },
};
