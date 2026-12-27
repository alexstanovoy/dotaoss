//! Generated `KitCalls` table and forwarders for `vengefulspirit`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, TrackingProjectile, World};
use dotaoss_proto::{Team, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub bounce_magic_missile: fn(&mut World, TrackingProjectile),
    pub cast_magic_missile: fn(&mut World, CastCx) -> CastResult,
    pub cast_nether_swap: fn(&mut World, CastCx) -> CastResult,
    pub cast_wave_of_terror: fn(&mut World, CastCx) -> CastResult,
    pub magic_missile_impact: fn(&mut World, TrackingProjectile),
    pub mark_retribution_on_fall: fn(&mut World, &crate::game::FallenBody, Option<Entity>),
    pub on_hero_death_vengefulspirit:
        fn(&mut World, &crate::game::FallenBody, Option<crate::game::Transform>),
    pub on_wave_of_terror_hit_hero: fn(&mut World, Entity, Entity),
    pub on_wave_of_terror_step: fn(&mut World, Entity, Team, Vec2),
    pub take_vengeance_illusion_respawn_pos: fn(&mut World, usize) -> Option<Vec2>,
    pub teardown_vengefulspirit: fn(&mut World, Entity, bool),
    pub tick_vengefulspirit: fn(&mut World),
}

impl World {
    #[inline]
    pub fn bounce_magic_missile(&mut self, a0: TrackingProjectile) {
        (self.kits.vengefulspirit.bounce_magic_missile)(self, a0)
    }
    #[inline]
    pub fn cast_magic_missile(&mut self, a0: CastCx) -> CastResult {
        (self.kits.vengefulspirit.cast_magic_missile)(self, a0)
    }
    #[inline]
    pub fn cast_nether_swap(&mut self, a0: CastCx) -> CastResult {
        (self.kits.vengefulspirit.cast_nether_swap)(self, a0)
    }
    #[inline]
    pub fn cast_wave_of_terror(&mut self, a0: CastCx) -> CastResult {
        (self.kits.vengefulspirit.cast_wave_of_terror)(self, a0)
    }
    #[inline]
    pub fn magic_missile_impact(&mut self, a0: TrackingProjectile) {
        (self.kits.vengefulspirit.magic_missile_impact)(self, a0)
    }
    #[inline]
    pub fn mark_retribution_on_fall(&mut self, a0: &crate::game::FallenBody, a1: Option<Entity>) {
        (self.kits.vengefulspirit.mark_retribution_on_fall)(self, a0, a1)
    }
    #[inline]
    pub fn on_hero_death_vengefulspirit(
        &mut self,
        a0: &crate::game::FallenBody,
        a1: Option<crate::game::Transform>,
    ) {
        (self.kits.vengefulspirit.on_hero_death_vengefulspirit)(self, a0, a1)
    }
    #[inline]
    pub fn on_wave_of_terror_hit_hero(&mut self, a0: Entity, a1: Entity) {
        (self.kits.vengefulspirit.on_wave_of_terror_hit_hero)(self, a0, a1)
    }
    #[inline]
    pub fn on_wave_of_terror_step(&mut self, a0: Entity, a1: Team, a2: Vec2) {
        (self.kits.vengefulspirit.on_wave_of_terror_step)(self, a0, a1, a2)
    }
    #[inline]
    pub fn take_vengeance_illusion_respawn_pos(&mut self, a0: usize) -> Option<Vec2> {
        (self.kits.vengefulspirit.take_vengeance_illusion_respawn_pos)(self, a0)
    }
    #[inline]
    pub fn teardown_vengefulspirit(&mut self, a0: Entity, a1: bool) {
        (self.kits.vengefulspirit.teardown_vengefulspirit)(self, a0, a1)
    }
    #[inline]
    pub fn tick_vengefulspirit(&mut self) {
        (self.kits.vengefulspirit.tick_vengefulspirit)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    bounce_magic_missile: |_: &mut World, _: TrackingProjectile| {
        panic!("kit call `vengefulspirit::bounce_magic_missile` invoked with stub KitCalls")
    },
    cast_magic_missile: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `vengefulspirit::cast_magic_missile` invoked with stub KitCalls")
    },
    cast_nether_swap: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `vengefulspirit::cast_nether_swap` invoked with stub KitCalls")
    },
    cast_wave_of_terror: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `vengefulspirit::cast_wave_of_terror` invoked with stub KitCalls")
    },
    magic_missile_impact: |_: &mut World, _: TrackingProjectile| {
        panic!("kit call `vengefulspirit::magic_missile_impact` invoked with stub KitCalls")
    },
    mark_retribution_on_fall: |_: &mut World, _: &crate::game::FallenBody, _: Option<Entity>| {
        panic!("kit call `vengefulspirit::mark_retribution_on_fall` invoked with stub KitCalls")
    },
    on_hero_death_vengefulspirit:
        |_: &mut World, _: &crate::game::FallenBody, _: Option<crate::game::Transform>| {
            panic!(
                "kit call `vengefulspirit::on_hero_death_vengefulspirit` invoked with stub KitCalls"
            )
        },
    on_wave_of_terror_hit_hero: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `vengefulspirit::on_wave_of_terror_hit_hero` invoked with stub KitCalls")
    },
    on_wave_of_terror_step: |_: &mut World, _: Entity, _: Team, _: Vec2| {
        panic!("kit call `vengefulspirit::on_wave_of_terror_step` invoked with stub KitCalls")
    },
    take_vengeance_illusion_respawn_pos: |_: &mut World, _: usize| -> Option<Vec2> {
        panic!(
            "kit call `vengefulspirit::take_vengeance_illusion_respawn_pos` invoked with stub KitCalls"
        )
    },
    teardown_vengefulspirit: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `vengefulspirit::teardown_vengefulspirit` invoked with stub KitCalls")
    },
    tick_vengefulspirit: |_: &mut World| {
        panic!("kit call `vengefulspirit::tick_vengefulspirit` invoked with stub KitCalls")
    },
};
