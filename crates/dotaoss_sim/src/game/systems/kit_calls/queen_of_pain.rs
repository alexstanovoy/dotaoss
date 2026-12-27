//! Generated `KitCalls` table and forwarders for `queen_of_pain`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, GroundWave, TrackingProjectile, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub apply_sonic_wave_hit: fn(&mut World, Entity, &GroundWave),
    pub cast_qop_blink: fn(&mut World, CastCx) -> CastResult,
    pub cast_scream_of_pain: fn(&mut World, CastCx) -> CastResult,
    pub cast_shadow_strike: fn(&mut World, CastCx) -> CastResult,
    pub cast_sonic_wave: fn(&mut World, CastCx) -> CastResult,
    pub emit_scepter_shadow_strike_scream: fn(&mut World, Entity, Entity),
    pub push_sonic_wave_tick: fn(&mut World, Option<Entity>, Entity, dotaoss_core::Damage),
    pub qop_dagger_impact: fn(&mut World, Entity, TrackingProjectile),
    pub scream_bolt_impact: fn(&mut World, Entity, TrackingProjectile),
    pub step_sonic_wave_knockback: fn(&mut World, Entity, i16, i16, i32, u16, u16),
}

impl World {
    #[inline]
    pub fn apply_sonic_wave_hit(&mut self, a0: Entity, a1: &GroundWave) {
        (self.kits.queen_of_pain.apply_sonic_wave_hit)(self, a0, a1)
    }
    #[inline]
    pub fn cast_qop_blink(&mut self, a0: CastCx) -> CastResult {
        (self.kits.queen_of_pain.cast_qop_blink)(self, a0)
    }
    #[inline]
    pub fn cast_scream_of_pain(&mut self, a0: CastCx) -> CastResult {
        (self.kits.queen_of_pain.cast_scream_of_pain)(self, a0)
    }
    #[inline]
    pub fn cast_shadow_strike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.queen_of_pain.cast_shadow_strike)(self, a0)
    }
    #[inline]
    pub fn cast_sonic_wave(&mut self, a0: CastCx) -> CastResult {
        (self.kits.queen_of_pain.cast_sonic_wave)(self, a0)
    }
    #[inline]
    pub fn emit_scepter_shadow_strike_scream(&mut self, a0: Entity, a1: Entity) {
        (self.kits.queen_of_pain.emit_scepter_shadow_strike_scream)(self, a0, a1)
    }
    #[inline]
    pub fn push_sonic_wave_tick(
        &mut self,
        a0: Option<Entity>,
        a1: Entity,
        a2: dotaoss_core::Damage,
    ) {
        (self.kits.queen_of_pain.push_sonic_wave_tick)(self, a0, a1, a2)
    }
    #[inline]
    pub fn qop_dagger_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.queen_of_pain.qop_dagger_impact)(self, a0, a1)
    }
    #[inline]
    pub fn scream_bolt_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.queen_of_pain.scream_bolt_impact)(self, a0, a1)
    }
    #[inline]
    pub fn step_sonic_wave_knockback(
        &mut self,
        a0: Entity,
        a1: i16,
        a2: i16,
        a3: i32,
        a4: u16,
        a5: u16,
    ) {
        (self.kits.queen_of_pain.step_sonic_wave_knockback)(self, a0, a1, a2, a3, a4, a5)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    apply_sonic_wave_hit: |_: &mut World, _: Entity, _: &GroundWave| {
        panic!("kit call `queen_of_pain::apply_sonic_wave_hit` invoked with stub KitCalls")
    },
    cast_qop_blink: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `queen_of_pain::cast_qop_blink` invoked with stub KitCalls")
    },
    cast_scream_of_pain: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `queen_of_pain::cast_scream_of_pain` invoked with stub KitCalls")
    },
    cast_shadow_strike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `queen_of_pain::cast_shadow_strike` invoked with stub KitCalls")
    },
    cast_sonic_wave: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `queen_of_pain::cast_sonic_wave` invoked with stub KitCalls")
    },
    emit_scepter_shadow_strike_scream: |_: &mut World, _: Entity, _: Entity| {
        panic!(
            "kit call `queen_of_pain::emit_scepter_shadow_strike_scream` invoked with stub KitCalls"
        )
    },
    push_sonic_wave_tick: |_: &mut World, _: Option<Entity>, _: Entity, _: dotaoss_core::Damage| {
        panic!("kit call `queen_of_pain::push_sonic_wave_tick` invoked with stub KitCalls")
    },
    qop_dagger_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `queen_of_pain::qop_dagger_impact` invoked with stub KitCalls")
    },
    scream_bolt_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `queen_of_pain::scream_bolt_impact` invoked with stub KitCalls")
    },
    step_sonic_wave_knockback: |_: &mut World,
                                _: Entity,
                                _: i16,
                                _: i16,
                                _: i32,
                                _: u16,
                                _: u16| {
        panic!("kit call `queen_of_pain::step_sonic_wave_knockback` invoked with stub KitCalls")
    },
};
