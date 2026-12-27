//! Generated `KitCalls` table and forwarders for `ogre_magi`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, TrackingProjectile, World};
use dotaoss_proto::{ItemId, Target};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_bloodlust: fn(&mut World, CastCx) -> CastResult,
    pub cast_fire_shield: fn(&mut World, CastCx) -> CastResult,
    pub cast_fireblast: fn(&mut World, CastCx) -> CastResult,
    pub cast_ignite: fn(&mut World, CastCx) -> CastResult,
    pub cast_unrefined_fireblast: fn(&mut World, CastCx) -> CastResult,
    pub ignite_impact: fn(&mut World, TrackingProjectile),
    pub launch_fire_shield_retaliation: fn(&mut World, Entity, Entity, Entity),
    pub on_attack_landed_ogre_magi: fn(&mut World, Entity, Entity),
    pub on_damage_ogre_magi: fn(&mut World, &[Landed]),
    pub on_item_cast_ogre_magi: fn(&mut World, Entity, ItemId, Target),
    pub tick_ogre_magi: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_bloodlust(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ogre_magi.cast_bloodlust)(self, a0)
    }
    #[inline]
    pub fn cast_fire_shield(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ogre_magi.cast_fire_shield)(self, a0)
    }
    #[inline]
    pub fn cast_fireblast(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ogre_magi.cast_fireblast)(self, a0)
    }
    #[inline]
    pub fn cast_ignite(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ogre_magi.cast_ignite)(self, a0)
    }
    #[inline]
    pub fn cast_unrefined_fireblast(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ogre_magi.cast_unrefined_fireblast)(self, a0)
    }
    #[inline]
    pub fn ignite_impact(&mut self, a0: TrackingProjectile) {
        (self.kits.ogre_magi.ignite_impact)(self, a0)
    }
    #[inline]
    pub fn launch_fire_shield_retaliation(&mut self, a0: Entity, a1: Entity, a2: Entity) {
        (self.kits.ogre_magi.launch_fire_shield_retaliation)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_attack_landed_ogre_magi(&mut self, a0: Entity, a1: Entity) {
        (self.kits.ogre_magi.on_attack_landed_ogre_magi)(self, a0, a1)
    }
    #[inline]
    pub fn on_damage_ogre_magi(&mut self, a0: &[Landed]) {
        (self.kits.ogre_magi.on_damage_ogre_magi)(self, a0)
    }
    #[inline]
    pub fn on_item_cast_ogre_magi(&mut self, a0: Entity, a1: ItemId, a2: Target) {
        (self.kits.ogre_magi.on_item_cast_ogre_magi)(self, a0, a1, a2)
    }
    #[inline]
    pub fn tick_ogre_magi(&mut self) {
        (self.kits.ogre_magi.tick_ogre_magi)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_bloodlust: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ogre_magi::cast_bloodlust` invoked with stub KitCalls")
    },
    cast_fire_shield: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ogre_magi::cast_fire_shield` invoked with stub KitCalls")
    },
    cast_fireblast: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ogre_magi::cast_fireblast` invoked with stub KitCalls")
    },
    cast_ignite: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ogre_magi::cast_ignite` invoked with stub KitCalls")
    },
    cast_unrefined_fireblast: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ogre_magi::cast_unrefined_fireblast` invoked with stub KitCalls")
    },
    ignite_impact: |_: &mut World, _: TrackingProjectile| {
        panic!("kit call `ogre_magi::ignite_impact` invoked with stub KitCalls")
    },
    launch_fire_shield_retaliation: |_: &mut World, _: Entity, _: Entity, _: Entity| {
        panic!("kit call `ogre_magi::launch_fire_shield_retaliation` invoked with stub KitCalls")
    },
    on_attack_landed_ogre_magi: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `ogre_magi::on_attack_landed_ogre_magi` invoked with stub KitCalls")
    },
    on_damage_ogre_magi: |_: &mut World, _: &[Landed]| {
        panic!("kit call `ogre_magi::on_damage_ogre_magi` invoked with stub KitCalls")
    },
    on_item_cast_ogre_magi: |_: &mut World, _: Entity, _: ItemId, _: Target| {
        panic!("kit call `ogre_magi::on_item_cast_ogre_magi` invoked with stub KitCalls")
    },
    tick_ogre_magi: |_: &mut World| {
        panic!("kit call `ogre_magi::tick_ogre_magi` invoked with stub KitCalls")
    },
};
