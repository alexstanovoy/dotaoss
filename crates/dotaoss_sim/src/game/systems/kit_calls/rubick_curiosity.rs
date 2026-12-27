//! Generated `KitCalls` table and forwarders for `rubick_curiosity`.

use crate::game::World;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub remember_curiosity_damage: fn(&mut World),
}

impl World {
    #[inline]
    pub fn remember_curiosity_damage(&mut self) {
        (self.kits.rubick_curiosity.remember_curiosity_damage)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    remember_curiosity_damage: |_: &mut World| {
        panic!("kit call `rubick_curiosity::remember_curiosity_damage` invoked with stub KitCalls")
    },
};
