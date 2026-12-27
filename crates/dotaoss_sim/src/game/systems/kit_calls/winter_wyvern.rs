//! Generated `KitCalls` table and forwarders for `winter_wyvern`.

use crate::engine::Entity;
use crate::game::systems::winter_wyvern::EddaPermit;
use crate::game::{CastCx, CastResult, Drift, Modifier, TrackingProjectile, World};
use dotaoss_proto::{Period, RejectReason};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_arctic_burn: fn(&mut World, CastCx) -> CastResult,
    pub cast_cold_embrace: fn(&mut World, CastCx) -> CastResult,
    pub cast_splinter_blast: fn(&mut World, CastCx) -> CastResult,
    pub cast_winters_curse: fn(&mut World, CastCx) -> CastResult,
    pub consume_edda: fn(&mut World, EddaPermit) -> Result<(), Drift>,
    pub edda_permit: fn(&World, Entity, usize) -> Result<EddaPermit, RejectReason>,
    pub finish_arctic_burn: fn(&mut World, Entity),
    pub on_attack_landed_winter_wyvern: fn(&mut World, Entity, Entity),
    pub on_cold_embrace_expired: fn(&mut World, Entity, &Modifier),
    pub pulse_arctic_burn: fn(&mut World, Entity, Option<Entity>, i32, Period),
    pub splinter_blast_primary_impact: fn(&mut World, Entity, TrackingProjectile),
    pub teardown_winter_wyvern: fn(&mut World, Entity, bool),
    pub tick_winter_wyvern: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_arctic_burn(&mut self, a0: CastCx) -> CastResult {
        (self.kits.winter_wyvern.cast_arctic_burn)(self, a0)
    }
    #[inline]
    pub fn cast_cold_embrace(&mut self, a0: CastCx) -> CastResult {
        (self.kits.winter_wyvern.cast_cold_embrace)(self, a0)
    }
    #[inline]
    pub fn cast_splinter_blast(&mut self, a0: CastCx) -> CastResult {
        (self.kits.winter_wyvern.cast_splinter_blast)(self, a0)
    }
    #[inline]
    pub fn cast_winters_curse(&mut self, a0: CastCx) -> CastResult {
        (self.kits.winter_wyvern.cast_winters_curse)(self, a0)
    }
    #[inline]
    pub fn consume_edda(&mut self, a0: EddaPermit) -> Result<(), Drift> {
        (self.kits.winter_wyvern.consume_edda)(self, a0)
    }
    #[inline]
    pub fn edda_permit(&self, a0: Entity, a1: usize) -> Result<EddaPermit, RejectReason> {
        (self.kits.winter_wyvern.edda_permit)(self, a0, a1)
    }
    #[inline]
    pub fn finish_arctic_burn(&mut self, a0: Entity) {
        (self.kits.winter_wyvern.finish_arctic_burn)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_winter_wyvern(&mut self, a0: Entity, a1: Entity) {
        (self.kits.winter_wyvern.on_attack_landed_winter_wyvern)(self, a0, a1)
    }
    #[inline]
    pub fn on_cold_embrace_expired(&mut self, a0: Entity, a1: &Modifier) {
        (self.kits.winter_wyvern.on_cold_embrace_expired)(self, a0, a1)
    }
    #[inline]
    pub fn pulse_arctic_burn(&mut self, a0: Entity, a1: Option<Entity>, a2: i32, a3: Period) {
        (self.kits.winter_wyvern.pulse_arctic_burn)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn splinter_blast_primary_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.winter_wyvern.splinter_blast_primary_impact)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_winter_wyvern(&mut self, a0: Entity, a1: bool) {
        (self.kits.winter_wyvern.teardown_winter_wyvern)(self, a0, a1)
    }
    #[inline]
    pub fn tick_winter_wyvern(&mut self) {
        (self.kits.winter_wyvern.tick_winter_wyvern)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_arctic_burn: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `winter_wyvern::cast_arctic_burn` invoked with stub KitCalls")
    },
    cast_cold_embrace: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `winter_wyvern::cast_cold_embrace` invoked with stub KitCalls")
    },
    cast_splinter_blast: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `winter_wyvern::cast_splinter_blast` invoked with stub KitCalls")
    },
    cast_winters_curse: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `winter_wyvern::cast_winters_curse` invoked with stub KitCalls")
    },
    consume_edda: |_: &mut World, _: EddaPermit| -> Result<(), Drift> {
        panic!("kit call `winter_wyvern::consume_edda` invoked with stub KitCalls")
    },
    edda_permit: |_: &World, _: Entity, _: usize| -> Result<EddaPermit, RejectReason> {
        panic!("kit call `winter_wyvern::edda_permit` invoked with stub KitCalls")
    },
    finish_arctic_burn: |_: &mut World, _: Entity| {
        panic!("kit call `winter_wyvern::finish_arctic_burn` invoked with stub KitCalls")
    },
    on_attack_landed_winter_wyvern: |_: &mut World, _: Entity, _: Entity| {
        panic!(
            "kit call `winter_wyvern::on_attack_landed_winter_wyvern` invoked with stub KitCalls"
        )
    },
    on_cold_embrace_expired: |_: &mut World, _: Entity, _: &Modifier| {
        panic!("kit call `winter_wyvern::on_cold_embrace_expired` invoked with stub KitCalls")
    },
    pulse_arctic_burn: |_: &mut World, _: Entity, _: Option<Entity>, _: i32, _: Period| {
        panic!("kit call `winter_wyvern::pulse_arctic_burn` invoked with stub KitCalls")
    },
    splinter_blast_primary_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `winter_wyvern::splinter_blast_primary_impact` invoked with stub KitCalls")
    },
    teardown_winter_wyvern: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `winter_wyvern::teardown_winter_wyvern` invoked with stub KitCalls")
    },
    tick_winter_wyvern: |_: &mut World| {
        panic!("kit call `winter_wyvern::tick_winter_wyvern` invoked with stub KitCalls")
    },
};
