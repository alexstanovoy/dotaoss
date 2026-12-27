//! Generated `KitCalls` table and forwarders for `phantom_assassin`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, TrackingProjectile, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub break_blur_on_attack: fn(&mut World, Entity, Entity),
    pub cast_blur: fn(&mut World, CastCx) -> CastResult,
    pub cast_fan_of_knives: fn(&mut World, CastCx) -> CastResult,
    pub cast_phantom_strike: fn(&mut World, CastCx) -> CastResult,
    pub cast_stifling_dagger: fn(&mut World, CastCx) -> CastResult,
    pub on_hero_death_phantom_assassin: fn(&mut World, &crate::game::FallenBody, Option<Entity>),
    pub settle_mark_of_death: fn(&mut World, Entity, Entity, bool, bool),
    pub stifling_dagger_impact: fn(&mut World, TrackingProjectile),
    pub teardown_phantom_assassin: fn(&mut World, Entity, bool),
    pub tick_phantom_assassin: fn(&mut World),
}

impl World {
    #[inline]
    pub fn break_blur_on_attack(&mut self, a0: Entity, a1: Entity) {
        (self.kits.phantom_assassin.break_blur_on_attack)(self, a0, a1)
    }
    #[inline]
    pub fn cast_blur(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phantom_assassin.cast_blur)(self, a0)
    }
    #[inline]
    pub fn cast_fan_of_knives(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phantom_assassin.cast_fan_of_knives)(self, a0)
    }
    #[inline]
    pub fn cast_phantom_strike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phantom_assassin.cast_phantom_strike)(self, a0)
    }
    #[inline]
    pub fn cast_stifling_dagger(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phantom_assassin.cast_stifling_dagger)(self, a0)
    }
    #[inline]
    pub fn on_hero_death_phantom_assassin(
        &mut self,
        a0: &crate::game::FallenBody,
        a1: Option<Entity>,
    ) {
        (self.kits.phantom_assassin.on_hero_death_phantom_assassin)(self, a0, a1)
    }
    #[inline]
    pub fn settle_mark_of_death(&mut self, a0: Entity, a1: Entity, a2: bool, a3: bool) {
        (self.kits.phantom_assassin.settle_mark_of_death)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn stifling_dagger_impact(&mut self, a0: TrackingProjectile) {
        (self.kits.phantom_assassin.stifling_dagger_impact)(self, a0)
    }
    #[inline]
    pub fn teardown_phantom_assassin(&mut self, a0: Entity, a1: bool) {
        (self.kits.phantom_assassin.teardown_phantom_assassin)(self, a0, a1)
    }
    #[inline]
    pub fn tick_phantom_assassin(&mut self) {
        (self.kits.phantom_assassin.tick_phantom_assassin)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    break_blur_on_attack: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `phantom_assassin::break_blur_on_attack` invoked with stub KitCalls")
    },
    cast_blur: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phantom_assassin::cast_blur` invoked with stub KitCalls")
    },
    cast_fan_of_knives: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phantom_assassin::cast_fan_of_knives` invoked with stub KitCalls")
    },
    cast_phantom_strike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phantom_assassin::cast_phantom_strike` invoked with stub KitCalls")
    },
    cast_stifling_dagger: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phantom_assassin::cast_stifling_dagger` invoked with stub KitCalls")
    },
    on_hero_death_phantom_assassin: |_: &mut World,
                                     _: &crate::game::FallenBody,
                                     _: Option<Entity>| {
        panic!(
            "kit call `phantom_assassin::on_hero_death_phantom_assassin` invoked with stub KitCalls"
        )
    },
    settle_mark_of_death: |_: &mut World, _: Entity, _: Entity, _: bool, _: bool| {
        panic!("kit call `phantom_assassin::settle_mark_of_death` invoked with stub KitCalls")
    },
    stifling_dagger_impact: |_: &mut World, _: TrackingProjectile| {
        panic!("kit call `phantom_assassin::stifling_dagger_impact` invoked with stub KitCalls")
    },
    teardown_phantom_assassin: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `phantom_assassin::teardown_phantom_assassin` invoked with stub KitCalls")
    },
    tick_phantom_assassin: |_: &mut World| {
        panic!("kit call `phantom_assassin::tick_phantom_assassin` invoked with stub KitCalls")
    },
};
