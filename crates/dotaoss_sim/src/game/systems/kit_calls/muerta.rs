//! Generated `KitCalls` table and forwarders for `muerta`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, TrackingProjectile, World};
use dotaoss_proto::Vec2;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_dead_shot: fn(&mut World, CastCx) -> CastResult,
    pub cast_pierce_the_veil: fn(&mut World, CastCx) -> CastResult,
    pub cast_spectral_slug: fn(&mut World, CastCx) -> CastResult,
    pub cast_the_calling: fn(&mut World, CastCx) -> CastResult,
    pub copy_dead_shot_level: fn(&mut World, Entity, Entity),
    pub dead_shot_impact: fn(&mut World, Entity, TrackingProjectile),
    pub maybe_trigger_gunslinger: fn(&mut World, Entity, Entity),
    pub on_hero_death_muerta: fn(&mut World, &crate::game::FallenBody, Option<Entity>),
    pub spectral_slug_impact: fn(&mut World, TrackingProjectile),
    pub take_dead_shot_aim: fn(&mut World, Entity, Entity) -> (usize, Option<Vec2>),
    pub teardown_muerta: fn(&mut World, Entity, bool, bool),
    pub tick_muerta: fn(&mut World),
    pub toggle_gunslinger: fn(&mut World, CastCx) -> CastResult,
}

impl World {
    #[inline]
    pub fn cast_dead_shot(&mut self, a0: CastCx) -> CastResult {
        (self.kits.muerta.cast_dead_shot)(self, a0)
    }
    #[inline]
    pub fn cast_pierce_the_veil(&mut self, a0: CastCx) -> CastResult {
        (self.kits.muerta.cast_pierce_the_veil)(self, a0)
    }
    #[inline]
    pub fn cast_spectral_slug(&mut self, a0: CastCx) -> CastResult {
        (self.kits.muerta.cast_spectral_slug)(self, a0)
    }
    #[inline]
    pub fn cast_the_calling(&mut self, a0: CastCx) -> CastResult {
        (self.kits.muerta.cast_the_calling)(self, a0)
    }
    #[inline]
    pub fn copy_dead_shot_level(&mut self, a0: Entity, a1: Entity) {
        (self.kits.muerta.copy_dead_shot_level)(self, a0, a1)
    }
    #[inline]
    pub fn dead_shot_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.muerta.dead_shot_impact)(self, a0, a1)
    }
    #[inline]
    pub fn maybe_trigger_gunslinger(&mut self, a0: Entity, a1: Entity) {
        (self.kits.muerta.maybe_trigger_gunslinger)(self, a0, a1)
    }
    #[inline]
    pub fn on_hero_death_muerta(&mut self, a0: &crate::game::FallenBody, a1: Option<Entity>) {
        (self.kits.muerta.on_hero_death_muerta)(self, a0, a1)
    }
    #[inline]
    pub fn spectral_slug_impact(&mut self, a0: TrackingProjectile) {
        (self.kits.muerta.spectral_slug_impact)(self, a0)
    }
    #[inline]
    pub fn take_dead_shot_aim(&mut self, a0: Entity, a1: Entity) -> (usize, Option<Vec2>) {
        (self.kits.muerta.take_dead_shot_aim)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_muerta(&mut self, a0: Entity, a1: bool, a2: bool) {
        (self.kits.muerta.teardown_muerta)(self, a0, a1, a2)
    }
    #[inline]
    pub fn tick_muerta(&mut self) {
        (self.kits.muerta.tick_muerta)(self)
    }
    #[inline]
    pub fn toggle_gunslinger(&mut self, a0: CastCx) -> CastResult {
        (self.kits.muerta.toggle_gunslinger)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_dead_shot: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `muerta::cast_dead_shot` invoked with stub KitCalls")
    },
    cast_pierce_the_veil: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `muerta::cast_pierce_the_veil` invoked with stub KitCalls")
    },
    cast_spectral_slug: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `muerta::cast_spectral_slug` invoked with stub KitCalls")
    },
    cast_the_calling: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `muerta::cast_the_calling` invoked with stub KitCalls")
    },
    copy_dead_shot_level: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `muerta::copy_dead_shot_level` invoked with stub KitCalls")
    },
    dead_shot_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `muerta::dead_shot_impact` invoked with stub KitCalls")
    },
    maybe_trigger_gunslinger: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `muerta::maybe_trigger_gunslinger` invoked with stub KitCalls")
    },
    on_hero_death_muerta: |_: &mut World, _: &crate::game::FallenBody, _: Option<Entity>| {
        panic!("kit call `muerta::on_hero_death_muerta` invoked with stub KitCalls")
    },
    spectral_slug_impact: |_: &mut World, _: TrackingProjectile| {
        panic!("kit call `muerta::spectral_slug_impact` invoked with stub KitCalls")
    },
    take_dead_shot_aim: |_: &mut World, _: Entity, _: Entity| -> (usize, Option<Vec2>) {
        panic!("kit call `muerta::take_dead_shot_aim` invoked with stub KitCalls")
    },
    teardown_muerta: |_: &mut World, _: Entity, _: bool, _: bool| {
        panic!("kit call `muerta::teardown_muerta` invoked with stub KitCalls")
    },
    tick_muerta: |_: &mut World| {
        panic!("kit call `muerta::tick_muerta` invoked with stub KitCalls")
    },
    toggle_gunslinger: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `muerta::toggle_gunslinger` invoked with stub KitCalls")
    },
};
