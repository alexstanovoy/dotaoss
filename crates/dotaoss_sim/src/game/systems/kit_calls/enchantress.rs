//! Generated `KitCalls` table and forwarders for `enchantress`.

use crate::game::{CastCx, CastResult, Entity, HitEffect, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_bunny_hop: fn(&mut World, CastCx) -> CastResult,
    pub cast_enchant: fn(&mut World, CastCx) -> CastResult,
    pub cast_little_friends: fn(&mut World, CastCx) -> CastResult,
    pub cast_natures_attendants: fn(&mut World, CastCx) -> CastResult,
    pub enchant_target_eligible: fn(&World, Entity, Entity, usize) -> bool,
    pub maybe_consume_impetus: fn(&mut World, Entity, Entity) -> HitEffect,
    pub on_attack_landed_enchantress: fn(&mut World, Entity, Entity, HitEffect),
    pub on_attack_start_enchantress: fn(&mut World, Entity, Entity),
    pub start_impetus_attack: fn(&mut World, Entity, crate::game::BookSlot, Target) -> bool,
    pub teardown_enchantress: fn(&mut World, Entity, bool),
    pub tick_enchantress: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_bunny_hop(&mut self, a0: CastCx) -> CastResult {
        (self.kits.enchantress.cast_bunny_hop)(self, a0)
    }
    #[inline]
    pub fn cast_enchant(&mut self, a0: CastCx) -> CastResult {
        (self.kits.enchantress.cast_enchant)(self, a0)
    }
    #[inline]
    pub fn cast_little_friends(&mut self, a0: CastCx) -> CastResult {
        (self.kits.enchantress.cast_little_friends)(self, a0)
    }
    #[inline]
    pub fn cast_natures_attendants(&mut self, a0: CastCx) -> CastResult {
        (self.kits.enchantress.cast_natures_attendants)(self, a0)
    }
    #[inline]
    pub fn enchant_target_eligible(&self, a0: Entity, a1: Entity, a2: usize) -> bool {
        (self.kits.enchantress.enchant_target_eligible)(self, a0, a1, a2)
    }
    #[inline]
    pub fn maybe_consume_impetus(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.enchantress.maybe_consume_impetus)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_enchantress(&mut self, a0: Entity, a1: Entity, a2: HitEffect) {
        (self.kits.enchantress.on_attack_landed_enchantress)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_attack_start_enchantress(&mut self, a0: Entity, a1: Entity) {
        (self.kits.enchantress.on_attack_start_enchantress)(self, a0, a1)
    }
    #[inline]
    pub fn start_impetus_attack(
        &mut self,
        a0: Entity,
        a1: crate::game::BookSlot,
        a2: Target,
    ) -> bool {
        (self.kits.enchantress.start_impetus_attack)(self, a0, a1, a2)
    }
    #[inline]
    pub fn teardown_enchantress(&mut self, a0: Entity, a1: bool) {
        (self.kits.enchantress.teardown_enchantress)(self, a0, a1)
    }
    #[inline]
    pub fn tick_enchantress(&mut self) {
        (self.kits.enchantress.tick_enchantress)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_bunny_hop: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `enchantress::cast_bunny_hop` invoked with stub KitCalls")
    },
    cast_enchant: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `enchantress::cast_enchant` invoked with stub KitCalls")
    },
    cast_little_friends: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `enchantress::cast_little_friends` invoked with stub KitCalls")
    },
    cast_natures_attendants: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `enchantress::cast_natures_attendants` invoked with stub KitCalls")
    },
    enchant_target_eligible: |_: &World, _: Entity, _: Entity, _: usize| -> bool {
        panic!("kit call `enchantress::enchant_target_eligible` invoked with stub KitCalls")
    },
    maybe_consume_impetus: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!("kit call `enchantress::maybe_consume_impetus` invoked with stub KitCalls")
    },
    on_attack_landed_enchantress: |_: &mut World, _: Entity, _: Entity, _: HitEffect| {
        panic!("kit call `enchantress::on_attack_landed_enchantress` invoked with stub KitCalls")
    },
    on_attack_start_enchantress: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `enchantress::on_attack_start_enchantress` invoked with stub KitCalls")
    },
    start_impetus_attack: |_: &mut World, _: Entity, _: crate::game::BookSlot, _: Target| -> bool {
        panic!("kit call `enchantress::start_impetus_attack` invoked with stub KitCalls")
    },
    teardown_enchantress: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `enchantress::teardown_enchantress` invoked with stub KitCalls")
    },
    tick_enchantress: |_: &mut World| {
        panic!("kit call `enchantress::tick_enchantress` invoked with stub KitCalls")
    },
};
