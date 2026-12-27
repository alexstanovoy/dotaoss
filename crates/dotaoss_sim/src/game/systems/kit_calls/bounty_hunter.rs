//! Generated `KitCalls` table and forwarders for `bounty_hunter`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, HitEffect, ShurikenFlight, TrackingProjectile, World};
use dotaoss_proto::Vec2;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub award_bounty_hunter_kill_bonuses: fn(&mut World, Entity, Vec2, &[i32]),
    pub cast_friendly_shadow: fn(&mut World, CastCx) -> CastResult,
    pub cast_jinada: fn(&mut World, CastCx) -> CastResult,
    pub cast_shadow_walk: fn(&mut World, CastCx) -> CastResult,
    pub cast_shuriken_toss: fn(&mut World, CastCx) -> CastResult,
    pub cast_track: fn(&mut World, CastCx) -> CastResult,
    pub end_wind_walk_on_hit: fn(&mut World, Entity, Entity),
    pub land_shuriken: fn(&mut World, Entity, TrackingProjectile, ShurikenFlight),
    pub maybe_consume_jinada: fn(&mut World, Entity, Entity) -> HitEffect,
    pub on_attack_landed_bounty_hunter: fn(&mut World, Entity, Entity, HitEffect),
    pub reveal_wind_walk: fn(&mut World, Entity) -> Option<u32>,
    pub teardown_bounty_hunter: fn(&mut World, Entity, bool, bool),
    pub tick_bounty_hunter: fn(&mut World),
}

impl World {
    #[inline]
    pub fn award_bounty_hunter_kill_bonuses(&mut self, a0: Entity, a1: Vec2, a2: &[i32]) {
        (self.kits.bounty_hunter.award_bounty_hunter_kill_bonuses)(self, a0, a1, a2)
    }
    #[inline]
    pub fn cast_friendly_shadow(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bounty_hunter.cast_friendly_shadow)(self, a0)
    }
    #[inline]
    pub fn cast_jinada(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bounty_hunter.cast_jinada)(self, a0)
    }
    #[inline]
    pub fn cast_shadow_walk(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bounty_hunter.cast_shadow_walk)(self, a0)
    }
    #[inline]
    pub fn cast_shuriken_toss(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bounty_hunter.cast_shuriken_toss)(self, a0)
    }
    #[inline]
    pub fn cast_track(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bounty_hunter.cast_track)(self, a0)
    }
    #[inline]
    pub fn end_wind_walk_on_hit(&mut self, a0: Entity, a1: Entity) {
        (self.kits.bounty_hunter.end_wind_walk_on_hit)(self, a0, a1)
    }
    #[inline]
    pub fn land_shuriken(&mut self, a0: Entity, a1: TrackingProjectile, a2: ShurikenFlight) {
        (self.kits.bounty_hunter.land_shuriken)(self, a0, a1, a2)
    }
    #[inline]
    pub fn maybe_consume_jinada(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.bounty_hunter.maybe_consume_jinada)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_bounty_hunter(&mut self, a0: Entity, a1: Entity, a2: HitEffect) {
        (self.kits.bounty_hunter.on_attack_landed_bounty_hunter)(self, a0, a1, a2)
    }
    #[inline]
    pub fn reveal_wind_walk(&mut self, a0: Entity) -> Option<u32> {
        (self.kits.bounty_hunter.reveal_wind_walk)(self, a0)
    }
    #[inline]
    pub fn teardown_bounty_hunter(&mut self, a0: Entity, a1: bool, a2: bool) {
        (self.kits.bounty_hunter.teardown_bounty_hunter)(self, a0, a1, a2)
    }
    #[inline]
    pub fn tick_bounty_hunter(&mut self) {
        (self.kits.bounty_hunter.tick_bounty_hunter)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    award_bounty_hunter_kill_bonuses: |_: &mut World, _: Entity, _: Vec2, _: &[i32]| {
        panic!(
            "kit call `bounty_hunter::award_bounty_hunter_kill_bonuses` invoked with stub KitCalls"
        )
    },
    cast_friendly_shadow: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bounty_hunter::cast_friendly_shadow` invoked with stub KitCalls")
    },
    cast_jinada: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bounty_hunter::cast_jinada` invoked with stub KitCalls")
    },
    cast_shadow_walk: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bounty_hunter::cast_shadow_walk` invoked with stub KitCalls")
    },
    cast_shuriken_toss: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bounty_hunter::cast_shuriken_toss` invoked with stub KitCalls")
    },
    cast_track: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bounty_hunter::cast_track` invoked with stub KitCalls")
    },
    end_wind_walk_on_hit: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `bounty_hunter::end_wind_walk_on_hit` invoked with stub KitCalls")
    },
    land_shuriken: |_: &mut World, _: Entity, _: TrackingProjectile, _: ShurikenFlight| {
        panic!("kit call `bounty_hunter::land_shuriken` invoked with stub KitCalls")
    },
    maybe_consume_jinada: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!("kit call `bounty_hunter::maybe_consume_jinada` invoked with stub KitCalls")
    },
    on_attack_landed_bounty_hunter: |_: &mut World, _: Entity, _: Entity, _: HitEffect| {
        panic!(
            "kit call `bounty_hunter::on_attack_landed_bounty_hunter` invoked with stub KitCalls"
        )
    },
    reveal_wind_walk: |_: &mut World, _: Entity| -> Option<u32> {
        panic!("kit call `bounty_hunter::reveal_wind_walk` invoked with stub KitCalls")
    },
    teardown_bounty_hunter: |_: &mut World, _: Entity, _: bool, _: bool| {
        panic!("kit call `bounty_hunter::teardown_bounty_hunter` invoked with stub KitCalls")
    },
    tick_bounty_hunter: |_: &mut World| {
        panic!("kit call `bounty_hunter::tick_bounty_hunter` invoked with stub KitCalls")
    },
};
