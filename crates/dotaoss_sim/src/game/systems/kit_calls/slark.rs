//! Generated `KitCalls` table and forwarders for `slark`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_dark_pact: fn(&mut World, CastCx) -> CastResult,
    pub cast_depth_shroud: fn(&mut World, CastCx) -> CastResult,
    pub cast_pounce: fn(&mut World, CastCx) -> CastResult,
    pub cast_saltwater_shiv: fn(&mut World, CastCx) -> CastResult,
    pub cast_shadow_dance: fn(&mut World, CastCx) -> CastResult,
    pub enforce_pounce_leashes: fn(&mut World),
    pub on_attack_landed_slark: fn(&mut World, Entity, Entity),
    pub on_hero_death_slark: fn(&mut World, &crate::game::FallenBody, Option<Entity>),
    pub on_neutral_damage_slark: fn(&mut World, &[Landed]),
    pub tick_slark: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_dark_pact(&mut self, a0: CastCx) -> CastResult {
        (self.kits.slark.cast_dark_pact)(self, a0)
    }
    #[inline]
    pub fn cast_depth_shroud(&mut self, a0: CastCx) -> CastResult {
        (self.kits.slark.cast_depth_shroud)(self, a0)
    }
    #[inline]
    pub fn cast_pounce(&mut self, a0: CastCx) -> CastResult {
        (self.kits.slark.cast_pounce)(self, a0)
    }
    #[inline]
    pub fn cast_saltwater_shiv(&mut self, a0: CastCx) -> CastResult {
        (self.kits.slark.cast_saltwater_shiv)(self, a0)
    }
    #[inline]
    pub fn cast_shadow_dance(&mut self, a0: CastCx) -> CastResult {
        (self.kits.slark.cast_shadow_dance)(self, a0)
    }
    #[inline]
    pub fn enforce_pounce_leashes(&mut self) {
        (self.kits.slark.enforce_pounce_leashes)(self)
    }
    #[inline]
    pub fn on_attack_landed_slark(&mut self, a0: Entity, a1: Entity) {
        (self.kits.slark.on_attack_landed_slark)(self, a0, a1)
    }
    #[inline]
    pub fn on_hero_death_slark(&mut self, a0: &crate::game::FallenBody, a1: Option<Entity>) {
        (self.kits.slark.on_hero_death_slark)(self, a0, a1)
    }
    #[inline]
    pub fn on_neutral_damage_slark(&mut self, a0: &[Landed]) {
        (self.kits.slark.on_neutral_damage_slark)(self, a0)
    }
    #[inline]
    pub fn tick_slark(&mut self) {
        (self.kits.slark.tick_slark)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_dark_pact: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `slark::cast_dark_pact` invoked with stub KitCalls")
    },
    cast_depth_shroud: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `slark::cast_depth_shroud` invoked with stub KitCalls")
    },
    cast_pounce: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `slark::cast_pounce` invoked with stub KitCalls")
    },
    cast_saltwater_shiv: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `slark::cast_saltwater_shiv` invoked with stub KitCalls")
    },
    cast_shadow_dance: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `slark::cast_shadow_dance` invoked with stub KitCalls")
    },
    enforce_pounce_leashes: |_: &mut World| {
        panic!("kit call `slark::enforce_pounce_leashes` invoked with stub KitCalls")
    },
    on_attack_landed_slark: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `slark::on_attack_landed_slark` invoked with stub KitCalls")
    },
    on_hero_death_slark: |_: &mut World, _: &crate::game::FallenBody, _: Option<Entity>| {
        panic!("kit call `slark::on_hero_death_slark` invoked with stub KitCalls")
    },
    on_neutral_damage_slark: |_: &mut World, _: &[Landed]| {
        panic!("kit call `slark::on_neutral_damage_slark` invoked with stub KitCalls")
    },
    tick_slark: |_: &mut World| panic!("kit call `slark::tick_slark` invoked with stub KitCalls"),
};
