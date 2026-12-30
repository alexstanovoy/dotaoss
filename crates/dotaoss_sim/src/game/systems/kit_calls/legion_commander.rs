//! Generated `KitCalls` table and forwarders for `legion_commander`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::AbilityId as Ab;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_duel: fn(&mut World, CastCx) -> CastResult,
    pub cast_overwhelming_odds: fn(&mut World, CastCx) -> CastResult,
    pub cast_press_the_attack: fn(&mut World, CastCx) -> CastResult,
    pub on_ability_cast_legion_commander: fn(&mut World, Entity, Ab),
    pub on_attack_landed_legion_commander: fn(&mut World, Entity, Entity, &Landed),
    pub on_attack_start_legion_commander: fn(&mut World, Entity, Entity),
    pub on_damage_legion_commander: fn(&mut World, &[Landed]),
    pub tick_legion_commander: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_duel(&mut self, a0: CastCx) -> CastResult {
        (self.kits.legion_commander.cast_duel)(self, a0)
    }
    #[inline]
    pub fn cast_overwhelming_odds(&mut self, a0: CastCx) -> CastResult {
        (self.kits.legion_commander.cast_overwhelming_odds)(self, a0)
    }
    #[inline]
    pub fn cast_press_the_attack(&mut self, a0: CastCx) -> CastResult {
        (self.kits.legion_commander.cast_press_the_attack)(self, a0)
    }
    #[inline]
    pub fn on_ability_cast_legion_commander(&mut self, a0: Entity, a1: Ab) {
        (self.kits.legion_commander.on_ability_cast_legion_commander)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_legion_commander(&mut self, a0: Entity, a1: Entity, a2: &Landed) {
        (self.kits.legion_commander.on_attack_landed_legion_commander)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_attack_start_legion_commander(&mut self, a0: Entity, a1: Entity) {
        (self.kits.legion_commander.on_attack_start_legion_commander)(self, a0, a1)
    }
    #[inline]
    pub fn on_damage_legion_commander(&mut self, a0: &[Landed]) {
        (self.kits.legion_commander.on_damage_legion_commander)(self, a0)
    }
    #[inline]
    pub fn tick_legion_commander(&mut self) {
        (self.kits.legion_commander.tick_legion_commander)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_duel: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `legion_commander::cast_duel` invoked with stub KitCalls")
    },
    cast_overwhelming_odds: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `legion_commander::cast_overwhelming_odds` invoked with stub KitCalls")
    },
    cast_press_the_attack: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `legion_commander::cast_press_the_attack` invoked with stub KitCalls")
    },
    on_ability_cast_legion_commander: |_: &mut World, _: Entity, _: Ab| {
        panic!(
            "kit call `legion_commander::on_ability_cast_legion_commander` invoked with stub KitCalls"
        )
    },
    on_attack_landed_legion_commander: |_: &mut World, _: Entity, _: Entity, _: &Landed| {
        panic!(
            "kit call `legion_commander::on_attack_landed_legion_commander` invoked with stub KitCalls"
        )
    },
    on_attack_start_legion_commander: |_: &mut World, _: Entity, _: Entity| {
        panic!(
            "kit call `legion_commander::on_attack_start_legion_commander` invoked with stub KitCalls"
        )
    },
    on_damage_legion_commander: |_: &mut World, _: &[Landed]| {
        panic!("kit call `legion_commander::on_damage_legion_commander` invoked with stub KitCalls")
    },
    tick_legion_commander: |_: &mut World| {
        panic!("kit call `legion_commander::tick_legion_commander` invoked with stub KitCalls")
    },
};
