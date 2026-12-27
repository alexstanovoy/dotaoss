//! Generated `KitCalls` table and forwarders for `rubick_steal`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::AbilityId as Ab;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_spell_steal: fn(&mut World, CastCx) -> CastResult,
    pub companion_ready_opt: fn(&World, Entity, Ab) -> Option<bool>,
    pub holds_stolen: fn(&World, Entity, Ab) -> bool,
    pub on_ability_cast_rubick: fn(&mut World, Entity, usize, Ab),
    pub remember_stolen_cooldowns: fn(&mut World, Entity),
    pub stolen_mana_reduction: fn(&World, Entity, Ab, u8) -> i32,
}

impl World {
    #[inline]
    pub fn cast_spell_steal(&mut self, a0: CastCx) -> CastResult {
        (self.kits.rubick_steal.cast_spell_steal)(self, a0)
    }
    #[inline]
    pub fn companion_ready_opt(&self, a0: Entity, a1: Ab) -> Option<bool> {
        (self.kits.rubick_steal.companion_ready_opt)(self, a0, a1)
    }
    #[inline]
    pub fn holds_stolen(&self, a0: Entity, a1: Ab) -> bool {
        (self.kits.rubick_steal.holds_stolen)(self, a0, a1)
    }
    #[inline]
    pub fn on_ability_cast_rubick(&mut self, a0: Entity, a1: usize, a2: Ab) {
        (self.kits.rubick_steal.on_ability_cast_rubick)(self, a0, a1, a2)
    }
    #[inline]
    pub fn remember_stolen_cooldowns(&mut self, a0: Entity) {
        (self.kits.rubick_steal.remember_stolen_cooldowns)(self, a0)
    }
    #[inline]
    pub fn stolen_mana_reduction(&self, a0: Entity, a1: Ab, a2: u8) -> i32 {
        (self.kits.rubick_steal.stolen_mana_reduction)(self, a0, a1, a2)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_spell_steal: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `rubick_steal::cast_spell_steal` invoked with stub KitCalls")
    },
    companion_ready_opt: |_: &World, _: Entity, _: Ab| -> Option<bool> {
        panic!("kit call `rubick_steal::companion_ready_opt` invoked with stub KitCalls")
    },
    holds_stolen: |_: &World, _: Entity, _: Ab| -> bool {
        panic!("kit call `rubick_steal::holds_stolen` invoked with stub KitCalls")
    },
    on_ability_cast_rubick: |_: &mut World, _: Entity, _: usize, _: Ab| {
        panic!("kit call `rubick_steal::on_ability_cast_rubick` invoked with stub KitCalls")
    },
    remember_stolen_cooldowns: |_: &mut World, _: Entity| {
        panic!("kit call `rubick_steal::remember_stolen_cooldowns` invoked with stub KitCalls")
    },
    stolen_mana_reduction: |_: &World, _: Entity, _: Ab, _: u8| -> i32 {
        panic!("kit call `rubick_steal::stolen_mana_reduction` invoked with stub KitCalls")
    },
};
