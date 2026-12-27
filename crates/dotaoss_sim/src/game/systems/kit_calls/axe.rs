//! Generated `KitCalls` table and forwarders for `axe`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_battle_hunger: fn(&mut World, CastCx) -> CastResult,
    pub cast_berserkers_call: fn(&mut World, CastCx) -> CastResult,
    pub cast_culling_blade: fn(&mut World, CastCx) -> CastResult,
    pub clear_battle_hunger_on_kill: fn(&mut World, Entity),
    pub init_one_man_army: fn(&mut World),
    pub on_attack_landed_counter_helix: fn(&mut World, Entity, Entity),
    pub on_attacked_counter_helix: fn(&mut World, Entity, Entity),
    pub tick_axe: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_battle_hunger(&mut self, a0: CastCx) -> CastResult {
        (self.kits.axe.cast_battle_hunger)(self, a0)
    }
    #[inline]
    pub fn cast_berserkers_call(&mut self, a0: CastCx) -> CastResult {
        (self.kits.axe.cast_berserkers_call)(self, a0)
    }
    #[inline]
    pub fn cast_culling_blade(&mut self, a0: CastCx) -> CastResult {
        (self.kits.axe.cast_culling_blade)(self, a0)
    }
    #[inline]
    pub fn clear_battle_hunger_on_kill(&mut self, a0: Entity) {
        (self.kits.axe.clear_battle_hunger_on_kill)(self, a0)
    }
    #[inline]
    pub fn init_one_man_army(&mut self) {
        (self.kits.axe.init_one_man_army)(self)
    }
    #[inline]
    pub fn on_attack_landed_counter_helix(&mut self, a0: Entity, a1: Entity) {
        (self.kits.axe.on_attack_landed_counter_helix)(self, a0, a1)
    }
    #[inline]
    pub fn on_attacked_counter_helix(&mut self, a0: Entity, a1: Entity) {
        (self.kits.axe.on_attacked_counter_helix)(self, a0, a1)
    }
    #[inline]
    pub fn tick_axe(&mut self) {
        (self.kits.axe.tick_axe)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_battle_hunger: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `axe::cast_battle_hunger` invoked with stub KitCalls")
    },
    cast_berserkers_call: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `axe::cast_berserkers_call` invoked with stub KitCalls")
    },
    cast_culling_blade: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `axe::cast_culling_blade` invoked with stub KitCalls")
    },
    clear_battle_hunger_on_kill: |_: &mut World, _: Entity| {
        panic!("kit call `axe::clear_battle_hunger_on_kill` invoked with stub KitCalls")
    },
    init_one_man_army: |_: &mut World| {
        panic!("kit call `axe::init_one_man_army` invoked with stub KitCalls")
    },
    on_attack_landed_counter_helix: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `axe::on_attack_landed_counter_helix` invoked with stub KitCalls")
    },
    on_attacked_counter_helix: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `axe::on_attacked_counter_helix` invoked with stub KitCalls")
    },
    tick_axe: |_: &mut World| panic!("kit call `axe::tick_axe` invoked with stub KitCalls"),
};
