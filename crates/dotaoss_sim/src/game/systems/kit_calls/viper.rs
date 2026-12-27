//! Generated `KitCalls` table and forwarders for `viper`.

use crate::engine::Entity;
use crate::game::{
    CastCx, CastResult, HitEffect, Landed, Modifier, NethertoxinShot, TrackingProjectile, World,
};
use dotaoss_proto::Fixed;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_nethertoxin: fn(&mut World, CastCx) -> CastResult,
    pub cast_nose_dive: fn(&mut World, CastCx) -> CastResult,
    pub cast_poison_attack: fn(&mut World, CastCx) -> CastResult,
    pub cast_viper_strike: fn(&mut World, CastCx) -> CastResult,
    pub end_nethertoxin_flight: fn(&mut World, &NethertoxinShot, dotaoss_proto::FlightEnd),
    pub is_enemy: fn(&World, Entity, Entity) -> bool,
    pub maybe_consume_poison_attack: fn(&mut World, Entity, Entity) -> HitEffect,
    pub on_attack_landed_viper: fn(&mut World, Entity, Entity, HitEffect, Fixed),
    pub on_damage_corrosive_skin: fn(&mut World, &[Landed]),
    pub tick_nethertoxin: fn(&mut World, Entity, Modifier),
    pub tick_viper: fn(&mut World),
    pub tick_viper_dot: fn(&mut World, Entity, Modifier),
    pub viper_strike_impact: fn(&mut World, Entity, TrackingProjectile),
}

impl World {
    #[inline]
    pub fn cast_nethertoxin(&mut self, a0: CastCx) -> CastResult {
        (self.kits.viper.cast_nethertoxin)(self, a0)
    }
    #[inline]
    pub fn cast_nose_dive(&mut self, a0: CastCx) -> CastResult {
        (self.kits.viper.cast_nose_dive)(self, a0)
    }
    #[inline]
    pub fn cast_poison_attack(&mut self, a0: CastCx) -> CastResult {
        (self.kits.viper.cast_poison_attack)(self, a0)
    }
    #[inline]
    pub fn cast_viper_strike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.viper.cast_viper_strike)(self, a0)
    }
    #[inline]
    pub fn end_nethertoxin_flight(&mut self, a0: &NethertoxinShot, a1: dotaoss_proto::FlightEnd) {
        (self.kits.viper.end_nethertoxin_flight)(self, a0, a1)
    }
    #[inline]
    pub fn is_enemy(&self, a0: Entity, a1: Entity) -> bool {
        (self.kits.viper.is_enemy)(self, a0, a1)
    }
    #[inline]
    pub fn maybe_consume_poison_attack(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.viper.maybe_consume_poison_attack)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_viper(&mut self, a0: Entity, a1: Entity, a2: HitEffect, a3: Fixed) {
        (self.kits.viper.on_attack_landed_viper)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn on_damage_corrosive_skin(&mut self, a0: &[Landed]) {
        (self.kits.viper.on_damage_corrosive_skin)(self, a0)
    }
    #[inline]
    pub fn tick_nethertoxin(&mut self, a0: Entity, a1: Modifier) {
        (self.kits.viper.tick_nethertoxin)(self, a0, a1)
    }
    #[inline]
    pub fn tick_viper(&mut self) {
        (self.kits.viper.tick_viper)(self)
    }
    #[inline]
    pub fn tick_viper_dot(&mut self, a0: Entity, a1: Modifier) {
        (self.kits.viper.tick_viper_dot)(self, a0, a1)
    }
    #[inline]
    pub fn viper_strike_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.viper.viper_strike_impact)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_nethertoxin: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `viper::cast_nethertoxin` invoked with stub KitCalls")
    },
    cast_nose_dive: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `viper::cast_nose_dive` invoked with stub KitCalls")
    },
    cast_poison_attack: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `viper::cast_poison_attack` invoked with stub KitCalls")
    },
    cast_viper_strike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `viper::cast_viper_strike` invoked with stub KitCalls")
    },
    end_nethertoxin_flight: |_: &mut World, _: &NethertoxinShot, _: dotaoss_proto::FlightEnd| {
        panic!("kit call `viper::end_nethertoxin_flight` invoked with stub KitCalls")
    },
    is_enemy: |_: &World, _: Entity, _: Entity| -> bool {
        panic!("kit call `viper::is_enemy` invoked with stub KitCalls")
    },
    maybe_consume_poison_attack: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!("kit call `viper::maybe_consume_poison_attack` invoked with stub KitCalls")
    },
    on_attack_landed_viper: |_: &mut World, _: Entity, _: Entity, _: HitEffect, _: Fixed| {
        panic!("kit call `viper::on_attack_landed_viper` invoked with stub KitCalls")
    },
    on_damage_corrosive_skin: |_: &mut World, _: &[Landed]| {
        panic!("kit call `viper::on_damage_corrosive_skin` invoked with stub KitCalls")
    },
    tick_nethertoxin: |_: &mut World, _: Entity, _: Modifier| {
        panic!("kit call `viper::tick_nethertoxin` invoked with stub KitCalls")
    },
    tick_viper: |_: &mut World| panic!("kit call `viper::tick_viper` invoked with stub KitCalls"),
    tick_viper_dot: |_: &mut World, _: Entity, _: Modifier| {
        panic!("kit call `viper::tick_viper_dot` invoked with stub KitCalls")
    },
    viper_strike_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `viper::viper_strike_impact` invoked with stub KitCalls")
    },
};
