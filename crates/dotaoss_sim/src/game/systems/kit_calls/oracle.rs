//! Generated `KitCalls` table and forwarders for `oracle`.

use crate::game::{
    CastCx, CastResult, Entity, FortunesEndImpact, Landed, Modifier, TrackingProjectile, World,
};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_false_promise: fn(&mut World, CastCx) -> CastResult,
    pub cast_fates_edict: fn(&mut World, CastCx) -> CastResult,
    pub cast_purifying_flames: fn(&mut World, CastCx) -> CastResult,
    pub cast_rain_of_destiny: fn(&mut World, CastCx) -> CastResult,
    pub fortunes_end_begins: fn(&mut World, CastCx) -> CastResult,
    pub fortunes_end_holds: fn(&mut World, Entity, Target) -> bool,
    pub fortunes_end_release: fn(&mut World, Entity, Target),
    pub impact_fortunes_end_projectile:
        fn(&mut World, Entity, TrackingProjectile, FortunesEndImpact),
    pub on_damage_oracle: fn(&mut World, &[Landed]),
    pub on_false_promise_expired: fn(&mut World, Entity, &Modifier),
    pub settle_false_promises: fn(&mut World),
    pub teardown_oracle: fn(&mut World, Entity, bool),
    pub tick_oracle: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_false_promise(&mut self, a0: CastCx) -> CastResult {
        (self.kits.oracle.cast_false_promise)(self, a0)
    }
    #[inline]
    pub fn cast_fates_edict(&mut self, a0: CastCx) -> CastResult {
        (self.kits.oracle.cast_fates_edict)(self, a0)
    }
    #[inline]
    pub fn cast_purifying_flames(&mut self, a0: CastCx) -> CastResult {
        (self.kits.oracle.cast_purifying_flames)(self, a0)
    }
    #[inline]
    pub fn cast_rain_of_destiny(&mut self, a0: CastCx) -> CastResult {
        (self.kits.oracle.cast_rain_of_destiny)(self, a0)
    }
    #[inline]
    pub fn fortunes_end_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.oracle.fortunes_end_begins)(self, a0)
    }
    #[inline]
    pub fn fortunes_end_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.oracle.fortunes_end_holds)(self, a0, a1)
    }
    #[inline]
    pub fn fortunes_end_release(&mut self, a0: Entity, a1: Target) {
        (self.kits.oracle.fortunes_end_release)(self, a0, a1)
    }
    #[inline]
    pub fn impact_fortunes_end_projectile(
        &mut self,
        a0: Entity,
        a1: TrackingProjectile,
        a2: FortunesEndImpact,
    ) {
        (self.kits.oracle.impact_fortunes_end_projectile)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_damage_oracle(&mut self, a0: &[Landed]) {
        (self.kits.oracle.on_damage_oracle)(self, a0)
    }
    #[inline]
    pub fn on_false_promise_expired(&mut self, a0: Entity, a1: &Modifier) {
        (self.kits.oracle.on_false_promise_expired)(self, a0, a1)
    }
    #[inline]
    pub fn settle_false_promises(&mut self) {
        (self.kits.oracle.settle_false_promises)(self)
    }
    #[inline]
    pub fn teardown_oracle(&mut self, a0: Entity, a1: bool) {
        (self.kits.oracle.teardown_oracle)(self, a0, a1)
    }
    #[inline]
    pub fn tick_oracle(&mut self) {
        (self.kits.oracle.tick_oracle)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_false_promise: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `oracle::cast_false_promise` invoked with stub KitCalls")
    },
    cast_fates_edict: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `oracle::cast_fates_edict` invoked with stub KitCalls")
    },
    cast_purifying_flames: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `oracle::cast_purifying_flames` invoked with stub KitCalls")
    },
    cast_rain_of_destiny: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `oracle::cast_rain_of_destiny` invoked with stub KitCalls")
    },
    fortunes_end_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `oracle::fortunes_end_begins` invoked with stub KitCalls")
    },
    fortunes_end_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `oracle::fortunes_end_holds` invoked with stub KitCalls")
    },
    fortunes_end_release: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `oracle::fortunes_end_release` invoked with stub KitCalls")
    },
    impact_fortunes_end_projectile: |_: &mut World,
                                     _: Entity,
                                     _: TrackingProjectile,
                                     _: FortunesEndImpact| {
        panic!("kit call `oracle::impact_fortunes_end_projectile` invoked with stub KitCalls")
    },
    on_damage_oracle: |_: &mut World, _: &[Landed]| {
        panic!("kit call `oracle::on_damage_oracle` invoked with stub KitCalls")
    },
    on_false_promise_expired: |_: &mut World, _: Entity, _: &Modifier| {
        panic!("kit call `oracle::on_false_promise_expired` invoked with stub KitCalls")
    },
    settle_false_promises: |_: &mut World| {
        panic!("kit call `oracle::settle_false_promises` invoked with stub KitCalls")
    },
    teardown_oracle: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `oracle::teardown_oracle` invoked with stub KitCalls")
    },
    tick_oracle: |_: &mut World| {
        panic!("kit call `oracle::tick_oracle` invoked with stub KitCalls")
    },
};
