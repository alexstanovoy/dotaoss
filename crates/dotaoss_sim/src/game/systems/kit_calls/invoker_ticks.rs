//! Generated `KitCalls` table and forwarders for `invoker_ticks`.

use crate::game::{Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub on_damage_invoker: fn(&mut World, &[Landed]),
}

impl World {
    #[inline]
    pub fn on_damage_invoker(&mut self, a0: &[Landed]) {
        (self.kits.invoker_ticks.on_damage_invoker)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    on_damage_invoker: |_: &mut World, _: &[Landed]| {
        panic!("kit call `invoker_ticks::on_damage_invoker` invoked with stub KitCalls")
    },
};
