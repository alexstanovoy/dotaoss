//! Generated `KitCalls` table and forwarders for `marci`.

use crate::game::{CastCx, CastResult, Entity, Landed, Landing, Push, World};
use dotaoss_proto::{AbilityId as Ab, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_marci_bodyguard: fn(&mut World, CastCx) -> CastResult,
    pub cast_marci_dispose: fn(&mut World, CastCx) -> CastResult,
    pub cast_marci_rebound: fn(&mut World, CastCx) -> CastResult,
    pub cast_marci_special_delivery: fn(&mut World, CastCx) -> CastResult,
    pub cast_marci_unleash: fn(&mut World, CastCx) -> CastResult,
    pub interrupt_marci_motion: fn(&mut World, Entity),
    pub land_marci_motion: fn(&mut World, Entity, Push, Vec2, Landing),
    pub on_ability_cast_marci: fn(&mut World, Entity, Ab),
    pub on_attack_landed_marci: fn(&mut World, Entity, Entity, &Landed),
    pub on_kill_marci: fn(&mut World, Entity, Entity),
    pub teardown_marci: fn(&mut World, Entity, bool),
    pub tick_marci: fn(&mut World),
    pub tick_rebound_dash: fn(&mut World, Entity, Vec2, Push),
}

impl World {
    #[inline]
    pub fn cast_marci_bodyguard(&mut self, a0: CastCx) -> CastResult {
        (self.kits.marci.cast_marci_bodyguard)(self, a0)
    }
    #[inline]
    pub fn cast_marci_dispose(&mut self, a0: CastCx) -> CastResult {
        (self.kits.marci.cast_marci_dispose)(self, a0)
    }
    #[inline]
    pub fn cast_marci_rebound(&mut self, a0: CastCx) -> CastResult {
        (self.kits.marci.cast_marci_rebound)(self, a0)
    }
    #[inline]
    pub fn cast_marci_special_delivery(&mut self, a0: CastCx) -> CastResult {
        (self.kits.marci.cast_marci_special_delivery)(self, a0)
    }
    #[inline]
    pub fn cast_marci_unleash(&mut self, a0: CastCx) -> CastResult {
        (self.kits.marci.cast_marci_unleash)(self, a0)
    }
    #[inline]
    pub fn interrupt_marci_motion(&mut self, a0: Entity) {
        (self.kits.marci.interrupt_marci_motion)(self, a0)
    }
    #[inline]
    pub fn land_marci_motion(&mut self, a0: Entity, a1: Push, a2: Vec2, a3: Landing) {
        (self.kits.marci.land_marci_motion)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn on_ability_cast_marci(&mut self, a0: Entity, a1: Ab) {
        (self.kits.marci.on_ability_cast_marci)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_marci(&mut self, a0: Entity, a1: Entity, a2: &Landed) {
        (self.kits.marci.on_attack_landed_marci)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_kill_marci(&mut self, a0: Entity, a1: Entity) {
        (self.kits.marci.on_kill_marci)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_marci(&mut self, a0: Entity, a1: bool) {
        (self.kits.marci.teardown_marci)(self, a0, a1)
    }
    #[inline]
    pub fn tick_marci(&mut self) {
        (self.kits.marci.tick_marci)(self)
    }
    #[inline]
    pub fn tick_rebound_dash(&mut self, a0: Entity, a1: Vec2, a2: Push) {
        (self.kits.marci.tick_rebound_dash)(self, a0, a1, a2)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_marci_bodyguard: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `marci::cast_marci_bodyguard` invoked with stub KitCalls")
    },
    cast_marci_dispose: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `marci::cast_marci_dispose` invoked with stub KitCalls")
    },
    cast_marci_rebound: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `marci::cast_marci_rebound` invoked with stub KitCalls")
    },
    cast_marci_special_delivery: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `marci::cast_marci_special_delivery` invoked with stub KitCalls")
    },
    cast_marci_unleash: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `marci::cast_marci_unleash` invoked with stub KitCalls")
    },
    interrupt_marci_motion: |_: &mut World, _: Entity| {
        panic!("kit call `marci::interrupt_marci_motion` invoked with stub KitCalls")
    },
    land_marci_motion: |_: &mut World, _: Entity, _: Push, _: Vec2, _: Landing| {
        panic!("kit call `marci::land_marci_motion` invoked with stub KitCalls")
    },
    on_ability_cast_marci: |_: &mut World, _: Entity, _: Ab| {
        panic!("kit call `marci::on_ability_cast_marci` invoked with stub KitCalls")
    },
    on_attack_landed_marci: |_: &mut World, _: Entity, _: Entity, _: &Landed| {
        panic!("kit call `marci::on_attack_landed_marci` invoked with stub KitCalls")
    },
    on_kill_marci: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `marci::on_kill_marci` invoked with stub KitCalls")
    },
    teardown_marci: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `marci::teardown_marci` invoked with stub KitCalls")
    },
    tick_marci: |_: &mut World| panic!("kit call `marci::tick_marci` invoked with stub KitCalls"),
    tick_rebound_dash: |_: &mut World, _: Entity, _: Vec2, _: Push| {
        panic!("kit call `marci::tick_rebound_dash` invoked with stub KitCalls")
    },
};
