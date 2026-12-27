//! Generated `KitCalls` table and forwarders for `meepo`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_divided_we_stand: fn(&mut World, CastCx) -> CastResult,
    pub cast_earthbind: fn(&mut World, CastCx) -> CastResult,
    pub cast_fling_release: fn(&mut World, CastCx) -> CastResult,
    pub cast_meepo_petrify: fn(&mut World, CastCx) -> CastResult,
    pub cast_poof: fn(&mut World, CastCx) -> CastResult,
    pub meepo_main: fn(&World, Entity) -> Entity,
    pub on_attack_landed_meepo: fn(&mut World, Entity, Entity),
    pub poof_destinations: fn(&World, Entity) -> Vec<Entity>,
    pub teardown_meepo: fn(&mut World, Entity),
    pub tick_meepo: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_divided_we_stand(&mut self, a0: CastCx) -> CastResult {
        (self.kits.meepo.cast_divided_we_stand)(self, a0)
    }
    #[inline]
    pub fn cast_earthbind(&mut self, a0: CastCx) -> CastResult {
        (self.kits.meepo.cast_earthbind)(self, a0)
    }
    #[inline]
    pub fn cast_fling_release(&mut self, a0: CastCx) -> CastResult {
        (self.kits.meepo.cast_fling_release)(self, a0)
    }
    #[inline]
    pub fn cast_meepo_petrify(&mut self, a0: CastCx) -> CastResult {
        (self.kits.meepo.cast_meepo_petrify)(self, a0)
    }
    #[inline]
    pub fn cast_poof(&mut self, a0: CastCx) -> CastResult {
        (self.kits.meepo.cast_poof)(self, a0)
    }
    #[inline]
    pub fn meepo_main(&self, a0: Entity) -> Entity {
        (self.kits.meepo.meepo_main)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_meepo(&mut self, a0: Entity, a1: Entity) {
        (self.kits.meepo.on_attack_landed_meepo)(self, a0, a1)
    }
    #[inline]
    pub fn poof_destinations(&self, a0: Entity) -> Vec<Entity> {
        (self.kits.meepo.poof_destinations)(self, a0)
    }
    #[inline]
    pub fn teardown_meepo(&mut self, a0: Entity) {
        (self.kits.meepo.teardown_meepo)(self, a0)
    }
    #[inline]
    pub fn tick_meepo(&mut self) {
        (self.kits.meepo.tick_meepo)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_divided_we_stand: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `meepo::cast_divided_we_stand` invoked with stub KitCalls")
    },
    cast_earthbind: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `meepo::cast_earthbind` invoked with stub KitCalls")
    },
    cast_fling_release: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `meepo::cast_fling_release` invoked with stub KitCalls")
    },
    cast_meepo_petrify: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `meepo::cast_meepo_petrify` invoked with stub KitCalls")
    },
    cast_poof: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `meepo::cast_poof` invoked with stub KitCalls")
    },
    meepo_main: |_: &World, _: Entity| -> Entity {
        panic!("kit call `meepo::meepo_main` invoked with stub KitCalls")
    },
    on_attack_landed_meepo: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `meepo::on_attack_landed_meepo` invoked with stub KitCalls")
    },
    poof_destinations: |_: &World, _: Entity| -> Vec<Entity> {
        panic!("kit call `meepo::poof_destinations` invoked with stub KitCalls")
    },
    teardown_meepo: |_: &mut World, _: Entity| {
        panic!("kit call `meepo::teardown_meepo` invoked with stub KitCalls")
    },
    tick_meepo: |_: &mut World| panic!("kit call `meepo::tick_meepo` invoked with stub KitCalls"),
};
