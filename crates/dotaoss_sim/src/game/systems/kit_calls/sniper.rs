//! Generated `KitCalls` table and forwarders for `sniper`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, TrackingProjectile, World};
use dotaoss_proto::{AbilityId as A, DamageKind as D, Target};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub assassinate_impact: fn(&mut World, Entity, TrackingProjectile),
    pub begin_assassinate_windup: fn(&mut World, Entity, Target),
    pub cast_assassinate: fn(&mut World, CastCx) -> CastResult,
    pub cast_concussive_grenade: fn(&mut World, CastCx) -> CastResult,
    pub cast_shrapnel: fn(&mut World, CastCx) -> CastResult,
    pub cast_take_aim: fn(&mut World, CastCx) -> CastResult,
    pub clear_assassinate_mark: fn(&mut World, Entity, Entity),
    pub concussive_grenade_impact: fn(&mut World, Entity, TrackingProjectile),
    pub hit: fn(&mut World, (Entity, A), Entity, i32, D),
    pub on_attack_landed_headshot: fn(&mut World, Entity, Entity),
    pub refresh_assassinate_on_hero_kill: fn(&mut World, Entity),
    pub tick_sniper: fn(&mut World),
}

impl World {
    #[inline]
    pub fn assassinate_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.sniper.assassinate_impact)(self, a0, a1)
    }
    #[inline]
    pub fn begin_assassinate_windup(&mut self, a0: Entity, a1: Target) {
        (self.kits.sniper.begin_assassinate_windup)(self, a0, a1)
    }
    #[inline]
    pub fn cast_assassinate(&mut self, a0: CastCx) -> CastResult {
        (self.kits.sniper.cast_assassinate)(self, a0)
    }
    #[inline]
    pub fn cast_concussive_grenade(&mut self, a0: CastCx) -> CastResult {
        (self.kits.sniper.cast_concussive_grenade)(self, a0)
    }
    #[inline]
    pub fn cast_shrapnel(&mut self, a0: CastCx) -> CastResult {
        (self.kits.sniper.cast_shrapnel)(self, a0)
    }
    #[inline]
    pub fn cast_take_aim(&mut self, a0: CastCx) -> CastResult {
        (self.kits.sniper.cast_take_aim)(self, a0)
    }
    #[inline]
    pub fn clear_assassinate_mark(&mut self, a0: Entity, a1: Entity) {
        (self.kits.sniper.clear_assassinate_mark)(self, a0, a1)
    }
    #[inline]
    pub fn concussive_grenade_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.sniper.concussive_grenade_impact)(self, a0, a1)
    }
    #[inline]
    pub fn hit(&mut self, a0: (Entity, A), a1: Entity, a2: i32, a3: D) {
        (self.kits.sniper.hit)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn on_attack_landed_headshot(&mut self, a0: Entity, a1: Entity) {
        (self.kits.sniper.on_attack_landed_headshot)(self, a0, a1)
    }
    #[inline]
    pub fn refresh_assassinate_on_hero_kill(&mut self, a0: Entity) {
        (self.kits.sniper.refresh_assassinate_on_hero_kill)(self, a0)
    }
    #[inline]
    pub fn tick_sniper(&mut self) {
        (self.kits.sniper.tick_sniper)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    assassinate_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `sniper::assassinate_impact` invoked with stub KitCalls")
    },
    begin_assassinate_windup: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `sniper::begin_assassinate_windup` invoked with stub KitCalls")
    },
    cast_assassinate: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `sniper::cast_assassinate` invoked with stub KitCalls")
    },
    cast_concussive_grenade: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `sniper::cast_concussive_grenade` invoked with stub KitCalls")
    },
    cast_shrapnel: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `sniper::cast_shrapnel` invoked with stub KitCalls")
    },
    cast_take_aim: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `sniper::cast_take_aim` invoked with stub KitCalls")
    },
    clear_assassinate_mark: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `sniper::clear_assassinate_mark` invoked with stub KitCalls")
    },
    concussive_grenade_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `sniper::concussive_grenade_impact` invoked with stub KitCalls")
    },
    hit: |_: &mut World, _: (Entity, A), _: Entity, _: i32, _: D| {
        panic!("kit call `sniper::hit` invoked with stub KitCalls")
    },
    on_attack_landed_headshot: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `sniper::on_attack_landed_headshot` invoked with stub KitCalls")
    },
    refresh_assassinate_on_hero_kill: |_: &mut World, _: Entity| {
        panic!("kit call `sniper::refresh_assassinate_on_hero_kill` invoked with stub KitCalls")
    },
    tick_sniper: |_: &mut World| {
        panic!("kit call `sniper::tick_sniper` invoked with stub KitCalls")
    },
};
