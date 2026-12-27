//! Generated `KitCalls` table and forwarders for `ursa`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Missed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_earthshock: fn(&mut World, CastCx) -> CastResult,
    pub cast_overpower: fn(&mut World, CastCx) -> CastResult,
    pub cast_ursa_enrage: fn(&mut World, CastCx) -> CastResult,
    pub consume_overpower_charge: fn(&mut World, Entity),
    pub on_attack_landed_ursa: fn(&mut World, Entity, Entity),
    pub on_attack_missed_ursa: fn(&mut World, &[Missed]),
    pub tick_ursa: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_earthshock(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ursa.cast_earthshock)(self, a0)
    }
    #[inline]
    pub fn cast_overpower(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ursa.cast_overpower)(self, a0)
    }
    #[inline]
    pub fn cast_ursa_enrage(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ursa.cast_ursa_enrage)(self, a0)
    }
    #[inline]
    pub fn consume_overpower_charge(&mut self, a0: Entity) {
        (self.kits.ursa.consume_overpower_charge)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_ursa(&mut self, a0: Entity, a1: Entity) {
        (self.kits.ursa.on_attack_landed_ursa)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_missed_ursa(&mut self, a0: &[Missed]) {
        (self.kits.ursa.on_attack_missed_ursa)(self, a0)
    }
    #[inline]
    pub fn tick_ursa(&mut self) {
        (self.kits.ursa.tick_ursa)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_earthshock: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ursa::cast_earthshock` invoked with stub KitCalls")
    },
    cast_overpower: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ursa::cast_overpower` invoked with stub KitCalls")
    },
    cast_ursa_enrage: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ursa::cast_ursa_enrage` invoked with stub KitCalls")
    },
    consume_overpower_charge: |_: &mut World, _: Entity| {
        panic!("kit call `ursa::consume_overpower_charge` invoked with stub KitCalls")
    },
    on_attack_landed_ursa: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `ursa::on_attack_landed_ursa` invoked with stub KitCalls")
    },
    on_attack_missed_ursa: |_: &mut World, _: &[Missed]| {
        panic!("kit call `ursa::on_attack_missed_ursa` invoked with stub KitCalls")
    },
    tick_ursa: |_: &mut World| panic!("kit call `ursa::tick_ursa` invoked with stub KitCalls"),
};
