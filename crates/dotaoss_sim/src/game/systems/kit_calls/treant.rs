//! Generated `KitCalls` table and forwarders for `treant`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::{Fixed, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub break_guise_on_attack: fn(&mut World, Entity),
    pub cast_eyes_in_the_forest: fn(&mut World, CastCx) -> CastResult,
    pub cast_leech_seed: fn(&mut World, CastCx) -> CastResult,
    pub cast_living_armor: fn(&mut World, CastCx) -> CastResult,
    pub cast_natures_grasp: fn(&mut World, CastCx) -> CastResult,
    pub cast_natures_guise: fn(&mut World, CastCx) -> CastResult,
    pub cast_overgrowth: fn(&mut World, CastCx) -> CastResult,
    pub has_standing_tree_within: fn(&World, Vec2, Fixed) -> bool,
    pub maybe_consume_leech_seed: fn(&mut World, Entity, Entity) -> crate::game::HitEffect,
    pub on_attack_landed_treant: fn(&mut World, Entity, Entity, &Landed),
    pub on_damage_treant: fn(&mut World, &[Landed]),
    pub remove_exhausted_living_armor: fn(&mut World),
    pub remove_eye_hosts: fn(&mut World) -> bool,
    pub teardown_treant: fn(&mut World, Entity, bool),
    pub tick_treant: fn(&mut World),
}

impl World {
    #[inline]
    pub fn break_guise_on_attack(&mut self, a0: Entity) {
        (self.kits.treant.break_guise_on_attack)(self, a0)
    }
    #[inline]
    pub fn cast_eyes_in_the_forest(&mut self, a0: CastCx) -> CastResult {
        (self.kits.treant.cast_eyes_in_the_forest)(self, a0)
    }
    #[inline]
    pub fn cast_leech_seed(&mut self, a0: CastCx) -> CastResult {
        (self.kits.treant.cast_leech_seed)(self, a0)
    }
    #[inline]
    pub fn cast_living_armor(&mut self, a0: CastCx) -> CastResult {
        (self.kits.treant.cast_living_armor)(self, a0)
    }
    #[inline]
    pub fn cast_natures_grasp(&mut self, a0: CastCx) -> CastResult {
        (self.kits.treant.cast_natures_grasp)(self, a0)
    }
    #[inline]
    pub fn cast_natures_guise(&mut self, a0: CastCx) -> CastResult {
        (self.kits.treant.cast_natures_guise)(self, a0)
    }
    #[inline]
    pub fn cast_overgrowth(&mut self, a0: CastCx) -> CastResult {
        (self.kits.treant.cast_overgrowth)(self, a0)
    }
    #[inline]
    pub fn has_standing_tree_within(&self, a0: Vec2, a1: Fixed) -> bool {
        (self.kits.treant.has_standing_tree_within)(self, a0, a1)
    }
    #[inline]
    pub fn maybe_consume_leech_seed(&mut self, a0: Entity, a1: Entity) -> crate::game::HitEffect {
        (self.kits.treant.maybe_consume_leech_seed)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_treant(&mut self, a0: Entity, a1: Entity, a2: &Landed) {
        (self.kits.treant.on_attack_landed_treant)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_damage_treant(&mut self, a0: &[Landed]) {
        (self.kits.treant.on_damage_treant)(self, a0)
    }
    #[inline]
    pub fn remove_exhausted_living_armor(&mut self) {
        (self.kits.treant.remove_exhausted_living_armor)(self)
    }
    #[inline]
    pub fn remove_eye_hosts(&mut self) -> bool {
        (self.kits.treant.remove_eye_hosts)(self)
    }
    #[inline]
    pub fn teardown_treant(&mut self, a0: Entity, a1: bool) {
        (self.kits.treant.teardown_treant)(self, a0, a1)
    }
    #[inline]
    pub fn tick_treant(&mut self) {
        (self.kits.treant.tick_treant)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    break_guise_on_attack: |_: &mut World, _: Entity| {
        panic!("kit call `treant::break_guise_on_attack` invoked with stub KitCalls")
    },
    cast_eyes_in_the_forest: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `treant::cast_eyes_in_the_forest` invoked with stub KitCalls")
    },
    cast_leech_seed: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `treant::cast_leech_seed` invoked with stub KitCalls")
    },
    cast_living_armor: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `treant::cast_living_armor` invoked with stub KitCalls")
    },
    cast_natures_grasp: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `treant::cast_natures_grasp` invoked with stub KitCalls")
    },
    cast_natures_guise: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `treant::cast_natures_guise` invoked with stub KitCalls")
    },
    cast_overgrowth: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `treant::cast_overgrowth` invoked with stub KitCalls")
    },
    has_standing_tree_within: |_: &World, _: Vec2, _: Fixed| -> bool {
        panic!("kit call `treant::has_standing_tree_within` invoked with stub KitCalls")
    },
    maybe_consume_leech_seed: |_: &mut World, _: Entity, _: Entity| -> crate::game::HitEffect {
        panic!("kit call `treant::maybe_consume_leech_seed` invoked with stub KitCalls")
    },
    on_attack_landed_treant: |_: &mut World, _: Entity, _: Entity, _: &Landed| {
        panic!("kit call `treant::on_attack_landed_treant` invoked with stub KitCalls")
    },
    on_damage_treant: |_: &mut World, _: &[Landed]| {
        panic!("kit call `treant::on_damage_treant` invoked with stub KitCalls")
    },
    remove_exhausted_living_armor: |_: &mut World| {
        panic!("kit call `treant::remove_exhausted_living_armor` invoked with stub KitCalls")
    },
    remove_eye_hosts: |_: &mut World| -> bool {
        panic!("kit call `treant::remove_eye_hosts` invoked with stub KitCalls")
    },
    teardown_treant: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `treant::teardown_treant` invoked with stub KitCalls")
    },
    tick_treant: |_: &mut World| {
        panic!("kit call `treant::tick_treant` invoked with stub KitCalls")
    },
};
