//! Generated `KitCalls` table and forwarders for `broodmother`.

use crate::game::systems::broodmother::SpiderlingPayload;
use crate::game::{CastCx, CastResult, Entity, TrackingProjectile, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_destroy_spin_web: fn(&mut World, CastCx) -> CastResult,
    pub cast_insatiable_hunger: fn(&mut World, CastCx) -> CastResult,
    pub cast_spawn_spiderlings: fn(&mut World, CastCx) -> CastResult,
    pub cast_spin_web: fn(&mut World, CastCx) -> CastResult,
    pub cast_sticky_snare: fn(&mut World, CastCx) -> CastResult,
    pub clear_broodmother_state: fn(&mut World, Entity, bool),
    pub on_attack_landed_broodmother: fn(&mut World, Entity, Entity),
    pub on_spawn_spiderlings_impact: fn(&mut World, Entity, TrackingProjectile, SpiderlingPayload),
    pub on_unit_death_broodmother: fn(&mut World, Entity, Option<Entity>),
    pub tick_broodmother: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_destroy_spin_web(&mut self, a0: CastCx) -> CastResult {
        (self.kits.broodmother.cast_destroy_spin_web)(self, a0)
    }
    #[inline]
    pub fn cast_insatiable_hunger(&mut self, a0: CastCx) -> CastResult {
        (self.kits.broodmother.cast_insatiable_hunger)(self, a0)
    }
    #[inline]
    pub fn cast_spawn_spiderlings(&mut self, a0: CastCx) -> CastResult {
        (self.kits.broodmother.cast_spawn_spiderlings)(self, a0)
    }
    #[inline]
    pub fn cast_spin_web(&mut self, a0: CastCx) -> CastResult {
        (self.kits.broodmother.cast_spin_web)(self, a0)
    }
    #[inline]
    pub fn cast_sticky_snare(&mut self, a0: CastCx) -> CastResult {
        (self.kits.broodmother.cast_sticky_snare)(self, a0)
    }
    #[inline]
    pub fn clear_broodmother_state(&mut self, a0: Entity, a1: bool) {
        (self.kits.broodmother.clear_broodmother_state)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_broodmother(&mut self, a0: Entity, a1: Entity) {
        (self.kits.broodmother.on_attack_landed_broodmother)(self, a0, a1)
    }
    #[inline]
    pub fn on_spawn_spiderlings_impact(
        &mut self,
        a0: Entity,
        a1: TrackingProjectile,
        a2: SpiderlingPayload,
    ) {
        (self.kits.broodmother.on_spawn_spiderlings_impact)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_unit_death_broodmother(&mut self, a0: Entity, a1: Option<Entity>) {
        (self.kits.broodmother.on_unit_death_broodmother)(self, a0, a1)
    }
    #[inline]
    pub fn tick_broodmother(&mut self) {
        (self.kits.broodmother.tick_broodmother)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_destroy_spin_web: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `broodmother::cast_destroy_spin_web` invoked with stub KitCalls")
    },
    cast_insatiable_hunger: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `broodmother::cast_insatiable_hunger` invoked with stub KitCalls")
    },
    cast_spawn_spiderlings: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `broodmother::cast_spawn_spiderlings` invoked with stub KitCalls")
    },
    cast_spin_web: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `broodmother::cast_spin_web` invoked with stub KitCalls")
    },
    cast_sticky_snare: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `broodmother::cast_sticky_snare` invoked with stub KitCalls")
    },
    clear_broodmother_state: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `broodmother::clear_broodmother_state` invoked with stub KitCalls")
    },
    on_attack_landed_broodmother: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `broodmother::on_attack_landed_broodmother` invoked with stub KitCalls")
    },
    on_spawn_spiderlings_impact: |_: &mut World,
                                  _: Entity,
                                  _: TrackingProjectile,
                                  _: SpiderlingPayload| {
        panic!("kit call `broodmother::on_spawn_spiderlings_impact` invoked with stub KitCalls")
    },
    on_unit_death_broodmother: |_: &mut World, _: Entity, _: Option<Entity>| {
        panic!("kit call `broodmother::on_unit_death_broodmother` invoked with stub KitCalls")
    },
    tick_broodmother: |_: &mut World| {
        panic!("kit call `broodmother::tick_broodmother` invoked with stub KitCalls")
    },
};
