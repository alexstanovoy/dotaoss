//! Generated `KitCalls` table and forwarders for `spirit_breaker`.

use crate::game::{CastCx, CastResult, Entity, World};
use dotaoss_proto::{AbilityId, Target};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_bulldoze: fn(&mut World, CastCx) -> CastResult,
    pub cast_charge_of_darkness: fn(&mut World, CastCx) -> CastResult,
    pub cast_nether_strike: fn(&mut World, CastCx) -> CastResult,
    pub cast_planar_pocket: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_greater_bash: fn(&mut World, Entity, Entity),
    pub on_spirit_breaker_stun: fn(&mut World, Entity, Entity),
    pub redirect_planar_pocket: fn(&World, Entity, AbilityId, Target) -> Option<Target>,
    pub redirect_planar_pocket_item:
        fn(&World, Entity, &dotaoss_core::ItemDef, Target) -> Option<Target>,
    pub retarget_charge_on_death: fn(&mut World, Entity),
    pub teardown_spirit_breaker: fn(&mut World, Entity, bool),
    pub tick_spirit_breaker: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_bulldoze(&mut self, a0: CastCx) -> CastResult {
        (self.kits.spirit_breaker.cast_bulldoze)(self, a0)
    }
    #[inline]
    pub fn cast_charge_of_darkness(&mut self, a0: CastCx) -> CastResult {
        (self.kits.spirit_breaker.cast_charge_of_darkness)(self, a0)
    }
    #[inline]
    pub fn cast_nether_strike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.spirit_breaker.cast_nether_strike)(self, a0)
    }
    #[inline]
    pub fn cast_planar_pocket(&mut self, a0: CastCx) -> CastResult {
        (self.kits.spirit_breaker.cast_planar_pocket)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_greater_bash(&mut self, a0: Entity, a1: Entity) {
        (self.kits.spirit_breaker.on_attack_landed_greater_bash)(self, a0, a1)
    }
    #[inline]
    pub fn on_spirit_breaker_stun(&mut self, a0: Entity, a1: Entity) {
        (self.kits.spirit_breaker.on_spirit_breaker_stun)(self, a0, a1)
    }
    #[inline]
    pub fn redirect_planar_pocket(&self, a0: Entity, a1: AbilityId, a2: Target) -> Option<Target> {
        (self.kits.spirit_breaker.redirect_planar_pocket)(self, a0, a1, a2)
    }
    #[inline]
    pub fn redirect_planar_pocket_item(
        &self,
        a0: Entity,
        a1: &dotaoss_core::ItemDef,
        a2: Target,
    ) -> Option<Target> {
        (self.kits.spirit_breaker.redirect_planar_pocket_item)(self, a0, a1, a2)
    }
    #[inline]
    pub fn retarget_charge_on_death(&mut self, a0: Entity) {
        (self.kits.spirit_breaker.retarget_charge_on_death)(self, a0)
    }
    #[inline]
    pub fn teardown_spirit_breaker(&mut self, a0: Entity, a1: bool) {
        (self.kits.spirit_breaker.teardown_spirit_breaker)(self, a0, a1)
    }
    #[inline]
    pub fn tick_spirit_breaker(&mut self) {
        (self.kits.spirit_breaker.tick_spirit_breaker)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_bulldoze: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `spirit_breaker::cast_bulldoze` invoked with stub KitCalls")
    },
    cast_charge_of_darkness: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `spirit_breaker::cast_charge_of_darkness` invoked with stub KitCalls")
    },
    cast_nether_strike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `spirit_breaker::cast_nether_strike` invoked with stub KitCalls")
    },
    cast_planar_pocket: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `spirit_breaker::cast_planar_pocket` invoked with stub KitCalls")
    },
    on_attack_landed_greater_bash: |_: &mut World, _: Entity, _: Entity| {
        panic!(
            "kit call `spirit_breaker::on_attack_landed_greater_bash` invoked with stub KitCalls"
        )
    },
    on_spirit_breaker_stun: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `spirit_breaker::on_spirit_breaker_stun` invoked with stub KitCalls")
    },
    redirect_planar_pocket: |_: &World, _: Entity, _: AbilityId, _: Target| -> Option<Target> {
        panic!("kit call `spirit_breaker::redirect_planar_pocket` invoked with stub KitCalls")
    },
    redirect_planar_pocket_item: |_: &World,
                                  _: Entity,
                                  _: &dotaoss_core::ItemDef,
                                  _: Target|
     -> Option<Target> {
        panic!("kit call `spirit_breaker::redirect_planar_pocket_item` invoked with stub KitCalls")
    },
    retarget_charge_on_death: |_: &mut World, _: Entity| {
        panic!("kit call `spirit_breaker::retarget_charge_on_death` invoked with stub KitCalls")
    },
    teardown_spirit_breaker: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `spirit_breaker::teardown_spirit_breaker` invoked with stub KitCalls")
    },
    tick_spirit_breaker: |_: &mut World| {
        panic!("kit call `spirit_breaker::tick_spirit_breaker` invoked with stub KitCalls")
    },
};
