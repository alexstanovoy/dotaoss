//! Generated `KitCalls` table and forwarders for `ancient_apparition`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, HitEffect, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_chilling_touch: fn(&mut World, CastCx) -> CastResult,
    pub cast_cold_feet: fn(&mut World, CastCx) -> CastResult,
    pub cast_ice_blast: fn(&mut World, CastCx) -> CastResult,
    pub cast_ice_blast_release: fn(&mut World, CastCx) -> CastResult,
    pub cast_ice_vortex: fn(&mut World, CastCx) -> CastResult,
    pub maybe_consume_chilling_touch: fn(&mut World, Entity, Entity) -> HitEffect,
    pub on_attack_landed_ancient_apparition: fn(&mut World, Entity, Entity, HitEffect),
    pub on_damage_ancient_apparition: fn(&mut World, &[Landed]),
    pub teardown_ancient_apparition: fn(&mut World, Entity, bool),
    pub tick_ancient_apparition: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_chilling_touch(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ancient_apparition.cast_chilling_touch)(self, a0)
    }
    #[inline]
    pub fn cast_cold_feet(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ancient_apparition.cast_cold_feet)(self, a0)
    }
    #[inline]
    pub fn cast_ice_blast(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ancient_apparition.cast_ice_blast)(self, a0)
    }
    #[inline]
    pub fn cast_ice_blast_release(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ancient_apparition.cast_ice_blast_release)(self, a0)
    }
    #[inline]
    pub fn cast_ice_vortex(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ancient_apparition.cast_ice_vortex)(self, a0)
    }
    #[inline]
    pub fn maybe_consume_chilling_touch(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.ancient_apparition.maybe_consume_chilling_touch)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_ancient_apparition(&mut self, a0: Entity, a1: Entity, a2: HitEffect) {
        (self
            .kits
            .ancient_apparition
            .on_attack_landed_ancient_apparition)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_damage_ancient_apparition(&mut self, a0: &[Landed]) {
        (self.kits.ancient_apparition.on_damage_ancient_apparition)(self, a0)
    }
    #[inline]
    pub fn teardown_ancient_apparition(&mut self, a0: Entity, a1: bool) {
        (self.kits.ancient_apparition.teardown_ancient_apparition)(self, a0, a1)
    }
    #[inline]
    pub fn tick_ancient_apparition(&mut self) {
        (self.kits.ancient_apparition.tick_ancient_apparition)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_chilling_touch: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ancient_apparition::cast_chilling_touch` invoked with stub KitCalls")
    },
    cast_cold_feet: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ancient_apparition::cast_cold_feet` invoked with stub KitCalls")
    },
    cast_ice_blast: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ancient_apparition::cast_ice_blast` invoked with stub KitCalls")
    },
    cast_ice_blast_release: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ancient_apparition::cast_ice_blast_release` invoked with stub KitCalls")
    },
    cast_ice_vortex: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ancient_apparition::cast_ice_vortex` invoked with stub KitCalls")
    },
    maybe_consume_chilling_touch: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!(
            "kit call `ancient_apparition::maybe_consume_chilling_touch` invoked with stub KitCalls"
        )
    },
    on_attack_landed_ancient_apparition: |_: &mut World, _: Entity, _: Entity, _: HitEffect| {
        panic!(
            "kit call `ancient_apparition::on_attack_landed_ancient_apparition` invoked with stub KitCalls"
        )
    },
    on_damage_ancient_apparition: |_: &mut World, _: &[Landed]| {
        panic!(
            "kit call `ancient_apparition::on_damage_ancient_apparition` invoked with stub KitCalls"
        )
    },
    teardown_ancient_apparition: |_: &mut World, _: Entity, _: bool| {
        panic!(
            "kit call `ancient_apparition::teardown_ancient_apparition` invoked with stub KitCalls"
        )
    },
    tick_ancient_apparition: |_: &mut World| {
        panic!("kit call `ancient_apparition::tick_ancient_apparition` invoked with stub KitCalls")
    },
};
