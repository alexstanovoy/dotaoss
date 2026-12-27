//! Generated `KitCalls` table and forwarders for `medusa`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Stats, World};
use dotaoss_proto::Fixed;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_gorgon_grasp: fn(&mut World, CastCx) -> CastResult,
    pub cast_mystic_snake: fn(&mut World, CastCx) -> CastResult,
    pub cast_stone_gaze: fn(&mut World, CastCx) -> CastResult,
    pub on_targeted_by_spell_cold_blooded: fn(&mut World, crate::game::systems::cast::CastCommit),
    pub teardown_medusa: fn(&mut World, Entity, bool),
    pub tick_medusa: fn(&mut World),
    pub toggle_split_shot: fn(&mut World, CastCx) -> CastResult,
    pub trigger_medusa_split_shot: fn(&mut World, Entity, Entity, Stats, Option<Fixed>),
}

impl World {
    #[inline]
    pub fn cast_gorgon_grasp(&mut self, a0: CastCx) -> CastResult {
        (self.kits.medusa.cast_gorgon_grasp)(self, a0)
    }
    #[inline]
    pub fn cast_mystic_snake(&mut self, a0: CastCx) -> CastResult {
        (self.kits.medusa.cast_mystic_snake)(self, a0)
    }
    #[inline]
    pub fn cast_stone_gaze(&mut self, a0: CastCx) -> CastResult {
        (self.kits.medusa.cast_stone_gaze)(self, a0)
    }
    #[inline]
    pub fn on_targeted_by_spell_cold_blooded(
        &mut self,
        a0: crate::game::systems::cast::CastCommit,
    ) {
        (self.kits.medusa.on_targeted_by_spell_cold_blooded)(self, a0)
    }
    #[inline]
    pub fn teardown_medusa(&mut self, a0: Entity, a1: bool) {
        (self.kits.medusa.teardown_medusa)(self, a0, a1)
    }
    #[inline]
    pub fn tick_medusa(&mut self) {
        (self.kits.medusa.tick_medusa)(self)
    }
    #[inline]
    pub fn toggle_split_shot(&mut self, a0: CastCx) -> CastResult {
        (self.kits.medusa.toggle_split_shot)(self, a0)
    }
    #[inline]
    pub fn trigger_medusa_split_shot(
        &mut self,
        a0: Entity,
        a1: Entity,
        a2: Stats,
        a3: Option<Fixed>,
    ) {
        (self.kits.medusa.trigger_medusa_split_shot)(self, a0, a1, a2, a3)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_gorgon_grasp: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `medusa::cast_gorgon_grasp` invoked with stub KitCalls")
    },
    cast_mystic_snake: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `medusa::cast_mystic_snake` invoked with stub KitCalls")
    },
    cast_stone_gaze: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `medusa::cast_stone_gaze` invoked with stub KitCalls")
    },
    on_targeted_by_spell_cold_blooded:
        |_: &mut World, _: crate::game::systems::cast::CastCommit| {
            panic!(
                "kit call `medusa::on_targeted_by_spell_cold_blooded` invoked with stub KitCalls"
            )
        },
    teardown_medusa: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `medusa::teardown_medusa` invoked with stub KitCalls")
    },
    tick_medusa: |_: &mut World| {
        panic!("kit call `medusa::tick_medusa` invoked with stub KitCalls")
    },
    toggle_split_shot: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `medusa::toggle_split_shot` invoked with stub KitCalls")
    },
    trigger_medusa_split_shot: |_: &mut World, _: Entity, _: Entity, _: Stats, _: Option<Fixed>| {
        panic!("kit call `medusa::trigger_medusa_split_shot` invoked with stub KitCalls")
    },
};
