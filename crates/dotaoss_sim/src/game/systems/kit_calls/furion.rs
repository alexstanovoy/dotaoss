//! Generated `KitCalls` table and forwarders for `furion`.

use crate::game::{CastCx, CastResult, Entity, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_force_of_nature: fn(&mut World, CastCx) -> CastResult,
    pub cast_sprout: fn(&mut World, CastCx) -> CastResult,
    pub cast_teleportation: fn(&mut World, CastCx) -> CastResult,
    pub cast_wrath_of_nature: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_furion: fn(&mut World, Entity, Entity),
    pub spirit_of_the_forest_pct: fn(&World, Entity, Entity) -> i32,
    pub teardown_furion: fn(&mut World, Entity, bool),
    pub tick_furion: fn(&mut World),
    pub treant_bonus_hero_damage: fn(&World, Entity, Entity) -> i32,
}

impl World {
    #[inline]
    pub fn cast_force_of_nature(&mut self, a0: CastCx) -> CastResult {
        (self.kits.furion.cast_force_of_nature)(self, a0)
    }
    #[inline]
    pub fn cast_sprout(&mut self, a0: CastCx) -> CastResult {
        (self.kits.furion.cast_sprout)(self, a0)
    }
    #[inline]
    pub fn cast_teleportation(&mut self, a0: CastCx) -> CastResult {
        (self.kits.furion.cast_teleportation)(self, a0)
    }
    #[inline]
    pub fn cast_wrath_of_nature(&mut self, a0: CastCx) -> CastResult {
        (self.kits.furion.cast_wrath_of_nature)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_furion(&mut self, a0: Entity, a1: Entity) {
        (self.kits.furion.on_attack_landed_furion)(self, a0, a1)
    }
    #[inline]
    pub fn spirit_of_the_forest_pct(&self, a0: Entity, a1: Entity) -> i32 {
        (self.kits.furion.spirit_of_the_forest_pct)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_furion(&mut self, a0: Entity, a1: bool) {
        (self.kits.furion.teardown_furion)(self, a0, a1)
    }
    #[inline]
    pub fn tick_furion(&mut self) {
        (self.kits.furion.tick_furion)(self)
    }
    #[inline]
    pub fn treant_bonus_hero_damage(&self, a0: Entity, a1: Entity) -> i32 {
        (self.kits.furion.treant_bonus_hero_damage)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_force_of_nature: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `furion::cast_force_of_nature` invoked with stub KitCalls")
    },
    cast_sprout: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `furion::cast_sprout` invoked with stub KitCalls")
    },
    cast_teleportation: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `furion::cast_teleportation` invoked with stub KitCalls")
    },
    cast_wrath_of_nature: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `furion::cast_wrath_of_nature` invoked with stub KitCalls")
    },
    on_attack_landed_furion: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `furion::on_attack_landed_furion` invoked with stub KitCalls")
    },
    spirit_of_the_forest_pct: |_: &World, _: Entity, _: Entity| -> i32 {
        panic!("kit call `furion::spirit_of_the_forest_pct` invoked with stub KitCalls")
    },
    teardown_furion: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `furion::teardown_furion` invoked with stub KitCalls")
    },
    tick_furion: |_: &mut World| {
        panic!("kit call `furion::tick_furion` invoked with stub KitCalls")
    },
    treant_bonus_hero_damage: |_: &World, _: Entity, _: Entity| -> i32 {
        panic!("kit call `furion::treant_bonus_hero_damage` invoked with stub KitCalls")
    },
};
