//! Generated `KitCalls` table and forwarders for `feast`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_feast: fn(&mut World, CastCx) -> CastResult,
    pub end_feast: fn(&mut World, Entity),
    pub tick_feasts: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_feast(&mut self, a0: CastCx) -> CastResult {
        (self.kits.feast.cast_feast)(self, a0)
    }
    #[inline]
    pub fn end_feast(&mut self, a0: Entity) {
        (self.kits.feast.end_feast)(self, a0)
    }
    #[inline]
    pub fn tick_feasts(&mut self) {
        (self.kits.feast.tick_feasts)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_feast: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `feast::cast_feast` invoked with stub KitCalls")
    },
    end_feast: |_: &mut World, _: Entity| {
        panic!("kit call `feast::end_feast` invoked with stub KitCalls")
    },
    tick_feasts: |_: &mut World| panic!("kit call `feast::tick_feasts` invoked with stub KitCalls"),
};
