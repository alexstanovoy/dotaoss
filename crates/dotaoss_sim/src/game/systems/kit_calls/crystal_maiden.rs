//! Generated `KitCalls` table and forwarders for `crystal_maiden`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Modifier, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_crystal_clone: fn(&mut World, CastCx) -> CastResult,
    pub cast_crystal_nova: fn(&mut World, CastCx) -> CastResult,
    pub cast_freezing_field_stop: fn(&mut World, CastCx) -> CastResult,
    pub cast_frostbite: fn(&mut World, CastCx) -> CastResult,
    pub freezing_field_begins: fn(&mut World, CastCx) -> CastResult,
    pub freezing_field_ends: fn(&mut World, Entity, Target),
    pub freezing_field_holds: fn(&mut World, Entity, Target) -> bool,
    pub is_own_clone: fn(&World, Entity, Entity) -> bool,
    pub on_ability_mana_spent_glacial_guard: fn(&mut World, Entity, i32),
    pub shatter_crystal_clone: fn(&mut World, Entity),
    pub tick_crystal_maiden: fn(&mut World),
    pub tick_freezing_field: fn(&mut World, Entity, Modifier),
    pub tick_frostbite: fn(&mut World, Entity, Modifier),
}

impl World {
    #[inline]
    pub fn cast_crystal_clone(&mut self, a0: CastCx) -> CastResult {
        (self.kits.crystal_maiden.cast_crystal_clone)(self, a0)
    }
    #[inline]
    pub fn cast_crystal_nova(&mut self, a0: CastCx) -> CastResult {
        (self.kits.crystal_maiden.cast_crystal_nova)(self, a0)
    }
    #[inline]
    pub fn cast_freezing_field_stop(&mut self, a0: CastCx) -> CastResult {
        (self.kits.crystal_maiden.cast_freezing_field_stop)(self, a0)
    }
    #[inline]
    pub fn cast_frostbite(&mut self, a0: CastCx) -> CastResult {
        (self.kits.crystal_maiden.cast_frostbite)(self, a0)
    }
    #[inline]
    pub fn freezing_field_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.crystal_maiden.freezing_field_begins)(self, a0)
    }
    #[inline]
    pub fn freezing_field_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.crystal_maiden.freezing_field_ends)(self, a0, a1)
    }
    #[inline]
    pub fn freezing_field_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.crystal_maiden.freezing_field_holds)(self, a0, a1)
    }
    #[inline]
    pub fn is_own_clone(&self, a0: Entity, a1: Entity) -> bool {
        (self.kits.crystal_maiden.is_own_clone)(self, a0, a1)
    }
    #[inline]
    pub fn on_ability_mana_spent_glacial_guard(&mut self, a0: Entity, a1: i32) {
        (self.kits.crystal_maiden.on_ability_mana_spent_glacial_guard)(self, a0, a1)
    }
    #[inline]
    pub fn shatter_crystal_clone(&mut self, a0: Entity) {
        (self.kits.crystal_maiden.shatter_crystal_clone)(self, a0)
    }
    #[inline]
    pub fn tick_crystal_maiden(&mut self) {
        (self.kits.crystal_maiden.tick_crystal_maiden)(self)
    }
    #[inline]
    pub fn tick_freezing_field(&mut self, a0: Entity, a1: Modifier) {
        (self.kits.crystal_maiden.tick_freezing_field)(self, a0, a1)
    }
    #[inline]
    pub fn tick_frostbite(&mut self, a0: Entity, a1: Modifier) {
        (self.kits.crystal_maiden.tick_frostbite)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_crystal_clone: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `crystal_maiden::cast_crystal_clone` invoked with stub KitCalls")
    },
    cast_crystal_nova: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `crystal_maiden::cast_crystal_nova` invoked with stub KitCalls")
    },
    cast_freezing_field_stop: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `crystal_maiden::cast_freezing_field_stop` invoked with stub KitCalls")
    },
    cast_frostbite: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `crystal_maiden::cast_frostbite` invoked with stub KitCalls")
    },
    freezing_field_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `crystal_maiden::freezing_field_begins` invoked with stub KitCalls")
    },
    freezing_field_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `crystal_maiden::freezing_field_ends` invoked with stub KitCalls")
    },
    freezing_field_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `crystal_maiden::freezing_field_holds` invoked with stub KitCalls")
    },
    is_own_clone: |_: &World, _: Entity, _: Entity| -> bool {
        panic!("kit call `crystal_maiden::is_own_clone` invoked with stub KitCalls")
    },
    on_ability_mana_spent_glacial_guard: |_: &mut World, _: Entity, _: i32| {
        panic!(
            "kit call `crystal_maiden::on_ability_mana_spent_glacial_guard` invoked with stub KitCalls"
        )
    },
    shatter_crystal_clone: |_: &mut World, _: Entity| {
        panic!("kit call `crystal_maiden::shatter_crystal_clone` invoked with stub KitCalls")
    },
    tick_crystal_maiden: |_: &mut World| {
        panic!("kit call `crystal_maiden::tick_crystal_maiden` invoked with stub KitCalls")
    },
    tick_freezing_field: |_: &mut World, _: Entity, _: Modifier| {
        panic!("kit call `crystal_maiden::tick_freezing_field` invoked with stub KitCalls")
    },
    tick_frostbite: |_: &mut World, _: Entity, _: Modifier| {
        panic!("kit call `crystal_maiden::tick_frostbite` invoked with stub KitCalls")
    },
};
