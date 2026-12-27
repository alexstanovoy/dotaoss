//! Generated `KitCalls` table and forwarders for `morphling_ticks`.

use crate::engine::Entity;
use crate::game::World;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub teardown_morphling: fn(&mut World, Entity),
    pub tick_morphling: fn(&mut World),
}

impl World {
    #[inline]
    pub fn teardown_morphling(&mut self, a0: Entity) {
        (self.kits.morphling_ticks.teardown_morphling)(self, a0)
    }
    #[inline]
    pub fn tick_morphling(&mut self) {
        (self.kits.morphling_ticks.tick_morphling)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    teardown_morphling: |_: &mut World, _: Entity| {
        panic!("kit call `morphling_ticks::teardown_morphling` invoked with stub KitCalls")
    },
    tick_morphling: |_: &mut World| {
        panic!("kit call `morphling_ticks::tick_morphling` invoked with stub KitCalls")
    },
};
