//! Generated `KitCalls` table and forwarders for `kez_ticks`.

use crate::engine::Entity;
use crate::game::{Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub on_damage_kez: fn(&mut World, &[Landed]),
    pub parries: fn(&World, Entity, Entity) -> bool,
    pub parry_incoming_attacks: fn(&mut World),
    pub tick_kez: fn(&mut World),
}

impl World {
    #[inline]
    pub fn on_damage_kez(&mut self, a0: &[Landed]) {
        (self.kits.kez_ticks.on_damage_kez)(self, a0)
    }
    #[inline]
    pub fn parries(&self, a0: Entity, a1: Entity) -> bool {
        (self.kits.kez_ticks.parries)(self, a0, a1)
    }
    #[inline]
    pub fn parry_incoming_attacks(&mut self) {
        (self.kits.kez_ticks.parry_incoming_attacks)(self)
    }
    #[inline]
    pub fn tick_kez(&mut self) {
        (self.kits.kez_ticks.tick_kez)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    on_damage_kez: |_: &mut World, _: &[Landed]| {
        panic!("kit call `kez_ticks::on_damage_kez` invoked with stub KitCalls")
    },
    parries: |_: &World, _: Entity, _: Entity| -> bool {
        panic!("kit call `kez_ticks::parries` invoked with stub KitCalls")
    },
    parry_incoming_attacks: |_: &mut World| {
        panic!("kit call `kez_ticks::parry_incoming_attacks` invoked with stub KitCalls")
    },
    tick_kez: |_: &mut World| panic!("kit call `kez_ticks::tick_kez` invoked with stub KitCalls"),
};
