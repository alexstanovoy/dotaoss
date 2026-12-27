//! Generated `KitCalls` table and forwarders for `magnataur`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_empower: fn(&mut World, CastCx) -> CastResult,
    pub cast_horn_toss: fn(&mut World, CastCx) -> CastResult,
    pub cast_reverse_polarity: fn(&mut World, CastCx) -> CastResult,
    pub cast_shockwave: fn(&mut World, CastCx) -> CastResult,
    pub cast_skewer: fn(&mut World, CastCx) -> CastResult,
    pub empower_cleave_on_attack: fn(&mut World, Entity, Entity, &Landed),
    pub teardown_magnataur: fn(&mut World, Entity, bool),
    pub tick_magnataur: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_empower(&mut self, a0: CastCx) -> CastResult {
        (self.kits.magnataur.cast_empower)(self, a0)
    }
    #[inline]
    pub fn cast_horn_toss(&mut self, a0: CastCx) -> CastResult {
        (self.kits.magnataur.cast_horn_toss)(self, a0)
    }
    #[inline]
    pub fn cast_reverse_polarity(&mut self, a0: CastCx) -> CastResult {
        (self.kits.magnataur.cast_reverse_polarity)(self, a0)
    }
    #[inline]
    pub fn cast_shockwave(&mut self, a0: CastCx) -> CastResult {
        (self.kits.magnataur.cast_shockwave)(self, a0)
    }
    #[inline]
    pub fn cast_skewer(&mut self, a0: CastCx) -> CastResult {
        (self.kits.magnataur.cast_skewer)(self, a0)
    }
    #[inline]
    pub fn empower_cleave_on_attack(&mut self, a0: Entity, a1: Entity, a2: &Landed) {
        (self.kits.magnataur.empower_cleave_on_attack)(self, a0, a1, a2)
    }
    #[inline]
    pub fn teardown_magnataur(&mut self, a0: Entity, a1: bool) {
        (self.kits.magnataur.teardown_magnataur)(self, a0, a1)
    }
    #[inline]
    pub fn tick_magnataur(&mut self) {
        (self.kits.magnataur.tick_magnataur)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_empower: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `magnataur::cast_empower` invoked with stub KitCalls")
    },
    cast_horn_toss: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `magnataur::cast_horn_toss` invoked with stub KitCalls")
    },
    cast_reverse_polarity: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `magnataur::cast_reverse_polarity` invoked with stub KitCalls")
    },
    cast_shockwave: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `magnataur::cast_shockwave` invoked with stub KitCalls")
    },
    cast_skewer: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `magnataur::cast_skewer` invoked with stub KitCalls")
    },
    empower_cleave_on_attack: |_: &mut World, _: Entity, _: Entity, _: &Landed| {
        panic!("kit call `magnataur::empower_cleave_on_attack` invoked with stub KitCalls")
    },
    teardown_magnataur: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `magnataur::teardown_magnataur` invoked with stub KitCalls")
    },
    tick_magnataur: |_: &mut World| {
        panic!("kit call `magnataur::tick_magnataur` invoked with stub KitCalls")
    },
};
