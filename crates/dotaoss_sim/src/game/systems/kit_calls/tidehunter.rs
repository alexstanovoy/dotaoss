//! Generated `KitCalls` table and forwarders for `tidehunter`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, GroundWave, Landed, TrackingProjectile, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub apply_gush_wave_hit: fn(&mut World, Entity, &GroundWave),
    pub apply_ravage_hit: fn(&mut World, Entity, &GroundWave),
    pub cast_anchor_smash: fn(&mut World, CastCx) -> CastResult,
    pub cast_dead_in_the_water: fn(&mut World, CastCx) -> CastResult,
    pub cast_gush: fn(&mut World, CastCx) -> CastResult,
    pub cast_kraken_shell: fn(&mut World, CastCx) -> CastResult,
    pub cast_ravage: fn(&mut World, CastCx) -> CastResult,
    pub dead_in_the_water_impact: fn(&mut World, Entity, TrackingProjectile),
    pub gush_impact: fn(&mut World, Entity, TrackingProjectile),
    pub land_ravage_damage: fn(&mut World, Entity, Option<Entity>, i32, u32),
    pub on_damage_kraken_shell: fn(&mut World, &[Landed]),
    pub on_hero_death_tidehunter:
        fn(&mut World, &crate::game::FallenBody, Option<Entity>, Option<Entity>),
    pub tick_tidehunter: fn(&mut World),
}

impl World {
    #[inline]
    pub fn apply_gush_wave_hit(&mut self, a0: Entity, a1: &GroundWave) {
        (self.kits.tidehunter.apply_gush_wave_hit)(self, a0, a1)
    }
    #[inline]
    pub fn apply_ravage_hit(&mut self, a0: Entity, a1: &GroundWave) {
        (self.kits.tidehunter.apply_ravage_hit)(self, a0, a1)
    }
    #[inline]
    pub fn cast_anchor_smash(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tidehunter.cast_anchor_smash)(self, a0)
    }
    #[inline]
    pub fn cast_dead_in_the_water(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tidehunter.cast_dead_in_the_water)(self, a0)
    }
    #[inline]
    pub fn cast_gush(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tidehunter.cast_gush)(self, a0)
    }
    #[inline]
    pub fn cast_kraken_shell(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tidehunter.cast_kraken_shell)(self, a0)
    }
    #[inline]
    pub fn cast_ravage(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tidehunter.cast_ravage)(self, a0)
    }
    #[inline]
    pub fn dead_in_the_water_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.tidehunter.dead_in_the_water_impact)(self, a0, a1)
    }
    #[inline]
    pub fn gush_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.tidehunter.gush_impact)(self, a0, a1)
    }
    #[inline]
    pub fn land_ravage_damage(&mut self, a0: Entity, a1: Option<Entity>, a2: i32, a3: u32) {
        (self.kits.tidehunter.land_ravage_damage)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn on_damage_kraken_shell(&mut self, a0: &[Landed]) {
        (self.kits.tidehunter.on_damage_kraken_shell)(self, a0)
    }
    #[inline]
    pub fn on_hero_death_tidehunter(
        &mut self,
        a0: &crate::game::FallenBody,
        a1: Option<Entity>,
        a2: Option<Entity>,
    ) {
        (self.kits.tidehunter.on_hero_death_tidehunter)(self, a0, a1, a2)
    }
    #[inline]
    pub fn tick_tidehunter(&mut self) {
        (self.kits.tidehunter.tick_tidehunter)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    apply_gush_wave_hit: |_: &mut World, _: Entity, _: &GroundWave| {
        panic!("kit call `tidehunter::apply_gush_wave_hit` invoked with stub KitCalls")
    },
    apply_ravage_hit: |_: &mut World, _: Entity, _: &GroundWave| {
        panic!("kit call `tidehunter::apply_ravage_hit` invoked with stub KitCalls")
    },
    cast_anchor_smash: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tidehunter::cast_anchor_smash` invoked with stub KitCalls")
    },
    cast_dead_in_the_water: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tidehunter::cast_dead_in_the_water` invoked with stub KitCalls")
    },
    cast_gush: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tidehunter::cast_gush` invoked with stub KitCalls")
    },
    cast_kraken_shell: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tidehunter::cast_kraken_shell` invoked with stub KitCalls")
    },
    cast_ravage: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tidehunter::cast_ravage` invoked with stub KitCalls")
    },
    dead_in_the_water_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `tidehunter::dead_in_the_water_impact` invoked with stub KitCalls")
    },
    gush_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `tidehunter::gush_impact` invoked with stub KitCalls")
    },
    land_ravage_damage: |_: &mut World, _: Entity, _: Option<Entity>, _: i32, _: u32| {
        panic!("kit call `tidehunter::land_ravage_damage` invoked with stub KitCalls")
    },
    on_damage_kraken_shell: |_: &mut World, _: &[Landed]| {
        panic!("kit call `tidehunter::on_damage_kraken_shell` invoked with stub KitCalls")
    },
    on_hero_death_tidehunter: |_: &mut World,
                               _: &crate::game::FallenBody,
                               _: Option<Entity>,
                               _: Option<Entity>| {
        panic!("kit call `tidehunter::on_hero_death_tidehunter` invoked with stub KitCalls")
    },
    tick_tidehunter: |_: &mut World| {
        panic!("kit call `tidehunter::tick_tidehunter` invoked with stub KitCalls")
    },
};
