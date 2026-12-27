//! Generated `KitCalls` table and forwarders for `skywrath_mage`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, GroundZone, Landed, World};
use dotaoss_proto::{AbilityId, Fixed, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_ancient_seal: fn(&mut World, CastCx) -> CastResult,
    pub cast_arcane_bolt: fn(&mut World, CastCx) -> CastResult,
    pub cast_concussive_shot: fn(&mut World, CastCx) -> CastResult,
    pub cast_mystic_flare: fn(&mut World, CastCx) -> CastResult,
    pub on_damage_skywrath_mage: fn(&mut World, &[Landed]),
    pub on_skywrath_projectile_impact: fn(&mut World, Entity, AbilityId, Vec2),
    pub pulse_mystic_flare: fn(&mut World, &GroundZone, Fixed),
}

impl World {
    #[inline]
    pub fn cast_ancient_seal(&mut self, a0: CastCx) -> CastResult {
        (self.kits.skywrath_mage.cast_ancient_seal)(self, a0)
    }
    #[inline]
    pub fn cast_arcane_bolt(&mut self, a0: CastCx) -> CastResult {
        (self.kits.skywrath_mage.cast_arcane_bolt)(self, a0)
    }
    #[inline]
    pub fn cast_concussive_shot(&mut self, a0: CastCx) -> CastResult {
        (self.kits.skywrath_mage.cast_concussive_shot)(self, a0)
    }
    #[inline]
    pub fn cast_mystic_flare(&mut self, a0: CastCx) -> CastResult {
        (self.kits.skywrath_mage.cast_mystic_flare)(self, a0)
    }
    #[inline]
    pub fn on_damage_skywrath_mage(&mut self, a0: &[Landed]) {
        (self.kits.skywrath_mage.on_damage_skywrath_mage)(self, a0)
    }
    #[inline]
    pub fn on_skywrath_projectile_impact(&mut self, a0: Entity, a1: AbilityId, a2: Vec2) {
        (self.kits.skywrath_mage.on_skywrath_projectile_impact)(self, a0, a1, a2)
    }
    #[inline]
    pub fn pulse_mystic_flare(&mut self, a0: &GroundZone, a1: Fixed) {
        (self.kits.skywrath_mage.pulse_mystic_flare)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_ancient_seal: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `skywrath_mage::cast_ancient_seal` invoked with stub KitCalls")
    },
    cast_arcane_bolt: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `skywrath_mage::cast_arcane_bolt` invoked with stub KitCalls")
    },
    cast_concussive_shot: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `skywrath_mage::cast_concussive_shot` invoked with stub KitCalls")
    },
    cast_mystic_flare: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `skywrath_mage::cast_mystic_flare` invoked with stub KitCalls")
    },
    on_damage_skywrath_mage: |_: &mut World, _: &[Landed]| {
        panic!("kit call `skywrath_mage::on_damage_skywrath_mage` invoked with stub KitCalls")
    },
    on_skywrath_projectile_impact: |_: &mut World, _: Entity, _: AbilityId, _: Vec2| {
        panic!("kit call `skywrath_mage::on_skywrath_projectile_impact` invoked with stub KitCalls")
    },
    pulse_mystic_flare: |_: &mut World, _: &GroundZone, _: Fixed| {
        panic!("kit call `skywrath_mage::pulse_mystic_flare` invoked with stub KitCalls")
    },
};
