//! Generated `KitCalls` table and forwarders for `hook`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_hook: fn(&mut World, CastCx) -> CastResult,
    pub let_go: fn(&mut World, Entity),
    pub tick_hooks: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_hook(&mut self, a0: CastCx) -> CastResult {
        (self.kits.hook.cast_hook)(self, a0)
    }
    #[inline]
    pub fn let_go(&mut self, a0: Entity) {
        (self.kits.hook.let_go)(self, a0)
    }
    #[inline]
    pub fn tick_hooks(&mut self) {
        (self.kits.hook.tick_hooks)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_hook: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `hook::cast_hook` invoked with stub KitCalls")
    },
    let_go: |_: &mut World, _: Entity| panic!("kit call `hook::let_go` invoked with stub KitCalls"),
    tick_hooks: |_: &mut World| panic!("kit call `hook::tick_hooks` invoked with stub KitCalls"),
};
