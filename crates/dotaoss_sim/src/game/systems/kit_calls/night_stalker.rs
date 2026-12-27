//! Generated `KitCalls` table and forwarders for `night_stalker`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_crippling_fear: fn(&mut World, CastCx) -> CastResult,
    pub cast_dark_ascension: fn(&mut World, CastCx) -> CastResult,
    pub cast_midnight_feast: fn(&mut World, CastCx) -> CastResult,
    pub cast_void: fn(&mut World, CastCx) -> CastResult,
    pub clear_dark_ascension_on_reset: fn(&mut World, Entity),
    pub on_attack_landed_night_stalker: fn(&mut World, &Landed, i32),
    pub tick_night_stalker: fn(&mut World),
    pub void_past_block: fn(&mut World, CastCx),
}

impl World {
    #[inline]
    pub fn cast_crippling_fear(&mut self, a0: CastCx) -> CastResult {
        (self.kits.night_stalker.cast_crippling_fear)(self, a0)
    }
    #[inline]
    pub fn cast_dark_ascension(&mut self, a0: CastCx) -> CastResult {
        (self.kits.night_stalker.cast_dark_ascension)(self, a0)
    }
    #[inline]
    pub fn cast_midnight_feast(&mut self, a0: CastCx) -> CastResult {
        (self.kits.night_stalker.cast_midnight_feast)(self, a0)
    }
    #[inline]
    pub fn cast_void(&mut self, a0: CastCx) -> CastResult {
        (self.kits.night_stalker.cast_void)(self, a0)
    }
    #[inline]
    pub fn clear_dark_ascension_on_reset(&mut self, a0: Entity) {
        (self.kits.night_stalker.clear_dark_ascension_on_reset)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_night_stalker(&mut self, a0: &Landed, a1: i32) {
        (self.kits.night_stalker.on_attack_landed_night_stalker)(self, a0, a1)
    }
    #[inline]
    pub fn tick_night_stalker(&mut self) {
        (self.kits.night_stalker.tick_night_stalker)(self)
    }
    #[inline]
    pub fn void_past_block(&mut self, a0: CastCx) {
        (self.kits.night_stalker.void_past_block)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_crippling_fear: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `night_stalker::cast_crippling_fear` invoked with stub KitCalls")
    },
    cast_dark_ascension: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `night_stalker::cast_dark_ascension` invoked with stub KitCalls")
    },
    cast_midnight_feast: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `night_stalker::cast_midnight_feast` invoked with stub KitCalls")
    },
    cast_void: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `night_stalker::cast_void` invoked with stub KitCalls")
    },
    clear_dark_ascension_on_reset: |_: &mut World, _: Entity| {
        panic!("kit call `night_stalker::clear_dark_ascension_on_reset` invoked with stub KitCalls")
    },
    on_attack_landed_night_stalker: |_: &mut World, _: &Landed, _: i32| {
        panic!(
            "kit call `night_stalker::on_attack_landed_night_stalker` invoked with stub KitCalls"
        )
    },
    tick_night_stalker: |_: &mut World| {
        panic!("kit call `night_stalker::tick_night_stalker` invoked with stub KitCalls")
    },
    void_past_block: |_: &mut World, _: CastCx| {
        panic!("kit call `night_stalker::void_past_block` invoked with stub KitCalls")
    },
};
