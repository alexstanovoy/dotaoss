//! Generated `KitCalls` table and forwarders for `mirana`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, HitEffect, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub autocast_quiver: fn(&mut World, Entity, Entity) -> HitEffect,
    pub break_moonlight_shadow_invis: fn(&mut World, Entity),
    pub cast_celestial_quiver: fn(&mut World, CastCx) -> CastResult,
    pub cast_leap: fn(&mut World, CastCx) -> CastResult,
    pub cast_moonlight_shadow: fn(&mut World, CastCx) -> CastResult,
    pub cast_sacred_arrow: fn(&mut World, CastCx) -> CastResult,
    pub cast_starfall: fn(&mut World, CastCx) -> CastResult,
    pub consume_temporary_quiver_charge: fn(&mut World, Entity) -> bool,
    pub has_leap_buff: fn(&World, Entity) -> bool,
    pub land_starfall: fn(&mut World, &crate::game::GroundZone, Option<Entity>, bool),
    pub on_quiver_landed: fn(&mut World, Entity, Entity, HitEffect),
    pub teardown_mirana: fn(&mut World, Entity, bool),
    pub tick_mirana: fn(&mut World),
}

impl World {
    #[inline]
    pub fn autocast_quiver(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.mirana.autocast_quiver)(self, a0, a1)
    }
    #[inline]
    pub fn break_moonlight_shadow_invis(&mut self, a0: Entity) {
        (self.kits.mirana.break_moonlight_shadow_invis)(self, a0)
    }
    #[inline]
    pub fn cast_celestial_quiver(&mut self, a0: CastCx) -> CastResult {
        (self.kits.mirana.cast_celestial_quiver)(self, a0)
    }
    #[inline]
    pub fn cast_leap(&mut self, a0: CastCx) -> CastResult {
        (self.kits.mirana.cast_leap)(self, a0)
    }
    #[inline]
    pub fn cast_moonlight_shadow(&mut self, a0: CastCx) -> CastResult {
        (self.kits.mirana.cast_moonlight_shadow)(self, a0)
    }
    #[inline]
    pub fn cast_sacred_arrow(&mut self, a0: CastCx) -> CastResult {
        (self.kits.mirana.cast_sacred_arrow)(self, a0)
    }
    #[inline]
    pub fn cast_starfall(&mut self, a0: CastCx) -> CastResult {
        (self.kits.mirana.cast_starfall)(self, a0)
    }
    #[inline]
    pub fn consume_temporary_quiver_charge(&mut self, a0: Entity) -> bool {
        (self.kits.mirana.consume_temporary_quiver_charge)(self, a0)
    }
    #[inline]
    pub fn has_leap_buff(&self, a0: Entity) -> bool {
        (self.kits.mirana.has_leap_buff)(self, a0)
    }
    #[inline]
    pub fn land_starfall(&mut self, a0: &crate::game::GroundZone, a1: Option<Entity>, a2: bool) {
        (self.kits.mirana.land_starfall)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_quiver_landed(&mut self, a0: Entity, a1: Entity, a2: HitEffect) {
        (self.kits.mirana.on_quiver_landed)(self, a0, a1, a2)
    }
    #[inline]
    pub fn teardown_mirana(&mut self, a0: Entity, a1: bool) {
        (self.kits.mirana.teardown_mirana)(self, a0, a1)
    }
    #[inline]
    pub fn tick_mirana(&mut self) {
        (self.kits.mirana.tick_mirana)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    autocast_quiver: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!("kit call `mirana::autocast_quiver` invoked with stub KitCalls")
    },
    break_moonlight_shadow_invis: |_: &mut World, _: Entity| {
        panic!("kit call `mirana::break_moonlight_shadow_invis` invoked with stub KitCalls")
    },
    cast_celestial_quiver: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `mirana::cast_celestial_quiver` invoked with stub KitCalls")
    },
    cast_leap: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `mirana::cast_leap` invoked with stub KitCalls")
    },
    cast_moonlight_shadow: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `mirana::cast_moonlight_shadow` invoked with stub KitCalls")
    },
    cast_sacred_arrow: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `mirana::cast_sacred_arrow` invoked with stub KitCalls")
    },
    cast_starfall: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `mirana::cast_starfall` invoked with stub KitCalls")
    },
    consume_temporary_quiver_charge: |_: &mut World, _: Entity| -> bool {
        panic!("kit call `mirana::consume_temporary_quiver_charge` invoked with stub KitCalls")
    },
    has_leap_buff: |_: &World, _: Entity| -> bool {
        panic!("kit call `mirana::has_leap_buff` invoked with stub KitCalls")
    },
    land_starfall: |_: &mut World, _: &crate::game::GroundZone, _: Option<Entity>, _: bool| {
        panic!("kit call `mirana::land_starfall` invoked with stub KitCalls")
    },
    on_quiver_landed: |_: &mut World, _: Entity, _: Entity, _: HitEffect| {
        panic!("kit call `mirana::on_quiver_landed` invoked with stub KitCalls")
    },
    teardown_mirana: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `mirana::teardown_mirana` invoked with stub KitCalls")
    },
    tick_mirana: |_: &mut World| {
        panic!("kit call `mirana::tick_mirana` invoked with stub KitCalls")
    },
};
