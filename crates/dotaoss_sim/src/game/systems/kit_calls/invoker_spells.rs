//! Generated `KitCalls` table and forwarders for `invoker_spells`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub break_ghost_walk: fn(&mut World, Entity),
    pub cast_alacrity: fn(&mut World, CastCx) -> CastResult,
    pub cast_chaos_meteor: fn(&mut World, CastCx) -> CastResult,
    pub cast_cold_snap: fn(&mut World, CastCx) -> CastResult,
    pub cast_deafening_blast: fn(&mut World, CastCx) -> CastResult,
    pub cast_emp: fn(&mut World, CastCx) -> CastResult,
    pub cast_forge_spirit: fn(&mut World, CastCx) -> CastResult,
    pub cast_ghost_walk: fn(&mut World, CastCx) -> CastResult,
    pub cast_ice_wall: fn(&mut World, CastCx) -> CastResult,
    pub cast_sun_strike: fn(&mut World, CastCx) -> CastResult,
    pub cast_tornado: fn(&mut World, CastCx) -> CastResult,
}

impl World {
    #[inline]
    pub fn break_ghost_walk(&mut self, a0: Entity) {
        (self.kits.invoker_spells.break_ghost_walk)(self, a0)
    }
    #[inline]
    pub fn cast_alacrity(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker_spells.cast_alacrity)(self, a0)
    }
    #[inline]
    pub fn cast_chaos_meteor(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker_spells.cast_chaos_meteor)(self, a0)
    }
    #[inline]
    pub fn cast_cold_snap(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker_spells.cast_cold_snap)(self, a0)
    }
    #[inline]
    pub fn cast_deafening_blast(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker_spells.cast_deafening_blast)(self, a0)
    }
    #[inline]
    pub fn cast_emp(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker_spells.cast_emp)(self, a0)
    }
    #[inline]
    pub fn cast_forge_spirit(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker_spells.cast_forge_spirit)(self, a0)
    }
    #[inline]
    pub fn cast_ghost_walk(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker_spells.cast_ghost_walk)(self, a0)
    }
    #[inline]
    pub fn cast_ice_wall(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker_spells.cast_ice_wall)(self, a0)
    }
    #[inline]
    pub fn cast_sun_strike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker_spells.cast_sun_strike)(self, a0)
    }
    #[inline]
    pub fn cast_tornado(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker_spells.cast_tornado)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    break_ghost_walk: |_: &mut World, _: Entity| {
        panic!("kit call `invoker_spells::break_ghost_walk` invoked with stub KitCalls")
    },
    cast_alacrity: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker_spells::cast_alacrity` invoked with stub KitCalls")
    },
    cast_chaos_meteor: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker_spells::cast_chaos_meteor` invoked with stub KitCalls")
    },
    cast_cold_snap: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker_spells::cast_cold_snap` invoked with stub KitCalls")
    },
    cast_deafening_blast: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker_spells::cast_deafening_blast` invoked with stub KitCalls")
    },
    cast_emp: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker_spells::cast_emp` invoked with stub KitCalls")
    },
    cast_forge_spirit: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker_spells::cast_forge_spirit` invoked with stub KitCalls")
    },
    cast_ghost_walk: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker_spells::cast_ghost_walk` invoked with stub KitCalls")
    },
    cast_ice_wall: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker_spells::cast_ice_wall` invoked with stub KitCalls")
    },
    cast_sun_strike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker_spells::cast_sun_strike` invoked with stub KitCalls")
    },
    cast_tornado: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker_spells::cast_tornado` invoked with stub KitCalls")
    },
};
