//! Generated `KitCalls` table and forwarders for `sven`.

use crate::engine::Entity;
use crate::game::admission::AbilityRef;
use crate::game::{CastCx, CastResult, Drift, TrackingProjectile, World};
use dotaoss_proto::Vec2;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_gods_strength: fn(&mut World, CastCx) -> CastResult,
    pub cast_storm_bolt: fn(&mut World, CastCx) -> CastResult,
    pub cast_warcry: fn(&mut World, CastCx) -> CastResult,
    pub release_stormbolt_of: fn(&mut World, Entity),
    pub release_stormbolt_sven: fn(&mut World, Entity, Vec2, Option<Entity>),
    pub storm_bolt_impact: fn(&mut World, Entity, TrackingProjectile),
    pub toggle_auto_cast: fn(&mut World, &AbilityRef) -> Result<(), Drift>,
}

impl World {
    #[inline]
    pub fn cast_gods_strength(&mut self, a0: CastCx) -> CastResult {
        (self.kits.sven.cast_gods_strength)(self, a0)
    }
    #[inline]
    pub fn cast_storm_bolt(&mut self, a0: CastCx) -> CastResult {
        (self.kits.sven.cast_storm_bolt)(self, a0)
    }
    #[inline]
    pub fn cast_warcry(&mut self, a0: CastCx) -> CastResult {
        (self.kits.sven.cast_warcry)(self, a0)
    }
    #[inline]
    pub fn release_stormbolt_of(&mut self, a0: Entity) {
        (self.kits.sven.release_stormbolt_of)(self, a0)
    }
    #[inline]
    pub fn release_stormbolt_sven(&mut self, a0: Entity, a1: Vec2, a2: Option<Entity>) {
        (self.kits.sven.release_stormbolt_sven)(self, a0, a1, a2)
    }
    #[inline]
    pub fn storm_bolt_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.sven.storm_bolt_impact)(self, a0, a1)
    }
    #[inline]
    pub fn toggle_auto_cast(&mut self, a0: &AbilityRef) -> Result<(), Drift> {
        (self.kits.sven.toggle_auto_cast)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_gods_strength: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `sven::cast_gods_strength` invoked with stub KitCalls")
    },
    cast_storm_bolt: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `sven::cast_storm_bolt` invoked with stub KitCalls")
    },
    cast_warcry: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `sven::cast_warcry` invoked with stub KitCalls")
    },
    release_stormbolt_of: |_: &mut World, _: Entity| {
        panic!("kit call `sven::release_stormbolt_of` invoked with stub KitCalls")
    },
    release_stormbolt_sven: |_: &mut World, _: Entity, _: Vec2, _: Option<Entity>| {
        panic!("kit call `sven::release_stormbolt_sven` invoked with stub KitCalls")
    },
    storm_bolt_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `sven::storm_bolt_impact` invoked with stub KitCalls")
    },
    toggle_auto_cast: |_: &mut World, _: &AbilityRef| -> Result<(), Drift> {
        panic!("kit call `sven::toggle_auto_cast` invoked with stub KitCalls")
    },
};
