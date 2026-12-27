//! Generated `KitCalls` table and forwarders for `hoodwink`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_acorn_shot: fn(&mut World, CastCx) -> CastResult,
    pub cast_bushwhack: fn(&mut World, CastCx) -> CastResult,
    pub cast_decoy: fn(&mut World, CastCx) -> CastResult,
    pub cast_hunters_boomerang: fn(&mut World, CastCx) -> CastResult,
    pub cast_scurry: fn(&mut World, CastCx) -> CastResult,
    pub cast_sharpshooter: fn(&mut World, CastCx) -> CastResult,
    pub cast_sharpshooter_release: fn(&mut World, CastCx) -> CastResult,
    pub filter_mistwoods_wayfarer_hits: fn(&mut World),
    pub on_damage_hoodwink: fn(&mut World, &[Landed]),
    pub teardown_hoodwink: fn(&mut World, Entity, bool),
    pub tick_hoodwink: fn(&mut World),
    pub trigger_hoodwink_decoy: fn(&mut World, Entity, Entity),
}

impl World {
    #[inline]
    pub fn cast_acorn_shot(&mut self, a0: CastCx) -> CastResult {
        (self.kits.hoodwink.cast_acorn_shot)(self, a0)
    }
    #[inline]
    pub fn cast_bushwhack(&mut self, a0: CastCx) -> CastResult {
        (self.kits.hoodwink.cast_bushwhack)(self, a0)
    }
    #[inline]
    pub fn cast_decoy(&mut self, a0: CastCx) -> CastResult {
        (self.kits.hoodwink.cast_decoy)(self, a0)
    }
    #[inline]
    pub fn cast_hunters_boomerang(&mut self, a0: CastCx) -> CastResult {
        (self.kits.hoodwink.cast_hunters_boomerang)(self, a0)
    }
    #[inline]
    pub fn cast_scurry(&mut self, a0: CastCx) -> CastResult {
        (self.kits.hoodwink.cast_scurry)(self, a0)
    }
    #[inline]
    pub fn cast_sharpshooter(&mut self, a0: CastCx) -> CastResult {
        (self.kits.hoodwink.cast_sharpshooter)(self, a0)
    }
    #[inline]
    pub fn cast_sharpshooter_release(&mut self, a0: CastCx) -> CastResult {
        (self.kits.hoodwink.cast_sharpshooter_release)(self, a0)
    }
    #[inline]
    pub fn filter_mistwoods_wayfarer_hits(&mut self) {
        (self.kits.hoodwink.filter_mistwoods_wayfarer_hits)(self)
    }
    #[inline]
    pub fn on_damage_hoodwink(&mut self, a0: &[Landed]) {
        (self.kits.hoodwink.on_damage_hoodwink)(self, a0)
    }
    #[inline]
    pub fn teardown_hoodwink(&mut self, a0: Entity, a1: bool) {
        (self.kits.hoodwink.teardown_hoodwink)(self, a0, a1)
    }
    #[inline]
    pub fn tick_hoodwink(&mut self) {
        (self.kits.hoodwink.tick_hoodwink)(self)
    }
    #[inline]
    pub fn trigger_hoodwink_decoy(&mut self, a0: Entity, a1: Entity) {
        (self.kits.hoodwink.trigger_hoodwink_decoy)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_acorn_shot: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `hoodwink::cast_acorn_shot` invoked with stub KitCalls")
    },
    cast_bushwhack: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `hoodwink::cast_bushwhack` invoked with stub KitCalls")
    },
    cast_decoy: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `hoodwink::cast_decoy` invoked with stub KitCalls")
    },
    cast_hunters_boomerang: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `hoodwink::cast_hunters_boomerang` invoked with stub KitCalls")
    },
    cast_scurry: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `hoodwink::cast_scurry` invoked with stub KitCalls")
    },
    cast_sharpshooter: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `hoodwink::cast_sharpshooter` invoked with stub KitCalls")
    },
    cast_sharpshooter_release: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `hoodwink::cast_sharpshooter_release` invoked with stub KitCalls")
    },
    filter_mistwoods_wayfarer_hits: |_: &mut World| {
        panic!("kit call `hoodwink::filter_mistwoods_wayfarer_hits` invoked with stub KitCalls")
    },
    on_damage_hoodwink: |_: &mut World, _: &[Landed]| {
        panic!("kit call `hoodwink::on_damage_hoodwink` invoked with stub KitCalls")
    },
    teardown_hoodwink: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `hoodwink::teardown_hoodwink` invoked with stub KitCalls")
    },
    tick_hoodwink: |_: &mut World| {
        panic!("kit call `hoodwink::tick_hoodwink` invoked with stub KitCalls")
    },
    trigger_hoodwink_decoy: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `hoodwink::trigger_hoodwink_decoy` invoked with stub KitCalls")
    },
};
