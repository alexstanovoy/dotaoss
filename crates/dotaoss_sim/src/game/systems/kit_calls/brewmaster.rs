//! Generated `KitCalls` table and forwarders for `brewmaster`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, TrackingProjectile, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub brawler_owner: fn(&World, Entity) -> Entity,
    pub brew_up_on_cast: fn(&mut World, Entity),
    pub cast_cinder_brew: fn(&mut World, CastCx) -> CastResult,
    pub cast_drunken_brawler: fn(&mut World, CastCx) -> CastResult,
    pub cast_liquid_courage: fn(&mut World, CastCx) -> CastResult,
    pub cast_primal_split: fn(&mut World, CastCx) -> CastResult,
    pub cast_thunder_clap: fn(&mut World, CastCx) -> CastResult,
    pub drunken_brawler_crit: fn(&mut World, Entity, Entity) -> Option<i32>,
    pub liquid_courage_impact: fn(&mut World, TrackingProjectile),
    pub on_damage_brewmaster: fn(&mut World, &[Landed]),
}

impl World {
    #[inline]
    pub fn brawler_owner(&self, a0: Entity) -> Entity {
        (self.kits.brewmaster.brawler_owner)(self, a0)
    }
    #[inline]
    pub fn brew_up_on_cast(&mut self, a0: Entity) {
        (self.kits.brewmaster.brew_up_on_cast)(self, a0)
    }
    #[inline]
    pub fn cast_cinder_brew(&mut self, a0: CastCx) -> CastResult {
        (self.kits.brewmaster.cast_cinder_brew)(self, a0)
    }
    #[inline]
    pub fn cast_drunken_brawler(&mut self, a0: CastCx) -> CastResult {
        (self.kits.brewmaster.cast_drunken_brawler)(self, a0)
    }
    #[inline]
    pub fn cast_liquid_courage(&mut self, a0: CastCx) -> CastResult {
        (self.kits.brewmaster.cast_liquid_courage)(self, a0)
    }
    #[inline]
    pub fn cast_primal_split(&mut self, a0: CastCx) -> CastResult {
        (self.kits.brewmaster.cast_primal_split)(self, a0)
    }
    #[inline]
    pub fn cast_thunder_clap(&mut self, a0: CastCx) -> CastResult {
        (self.kits.brewmaster.cast_thunder_clap)(self, a0)
    }
    #[inline]
    pub fn drunken_brawler_crit(&mut self, a0: Entity, a1: Entity) -> Option<i32> {
        (self.kits.brewmaster.drunken_brawler_crit)(self, a0, a1)
    }
    #[inline]
    pub fn liquid_courage_impact(&mut self, a0: TrackingProjectile) {
        (self.kits.brewmaster.liquid_courage_impact)(self, a0)
    }
    #[inline]
    pub fn on_damage_brewmaster(&mut self, a0: &[Landed]) {
        (self.kits.brewmaster.on_damage_brewmaster)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    brawler_owner: |_: &World, _: Entity| -> Entity {
        panic!("kit call `brewmaster::brawler_owner` invoked with stub KitCalls")
    },
    brew_up_on_cast: |_: &mut World, _: Entity| {
        panic!("kit call `brewmaster::brew_up_on_cast` invoked with stub KitCalls")
    },
    cast_cinder_brew: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `brewmaster::cast_cinder_brew` invoked with stub KitCalls")
    },
    cast_drunken_brawler: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `brewmaster::cast_drunken_brawler` invoked with stub KitCalls")
    },
    cast_liquid_courage: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `brewmaster::cast_liquid_courage` invoked with stub KitCalls")
    },
    cast_primal_split: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `brewmaster::cast_primal_split` invoked with stub KitCalls")
    },
    cast_thunder_clap: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `brewmaster::cast_thunder_clap` invoked with stub KitCalls")
    },
    drunken_brawler_crit: |_: &mut World, _: Entity, _: Entity| -> Option<i32> {
        panic!("kit call `brewmaster::drunken_brawler_crit` invoked with stub KitCalls")
    },
    liquid_courage_impact: |_: &mut World, _: TrackingProjectile| {
        panic!("kit call `brewmaster::liquid_courage_impact` invoked with stub KitCalls")
    },
    on_damage_brewmaster: |_: &mut World, _: &[Landed]| {
        panic!("kit call `brewmaster::on_damage_brewmaster` invoked with stub KitCalls")
    },
};
