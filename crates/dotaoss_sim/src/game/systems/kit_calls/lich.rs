//! Generated `KitCalls` table and forwarders for `lich`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Event, TrackingProjectile, World};
use dotaoss_proto::{Target, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_chain_frost: fn(&mut World, CastCx) -> CastResult,
    pub cast_death_charge: fn(&mut World, CastCx) -> CastResult,
    pub cast_during_scepter_gaze:
        fn(&mut World, Entity, crate::game::BookSlot, Target, &mut Vec<Event>) -> bool,
    pub cast_frost_blast: fn(&mut World, CastCx) -> CastResult,
    pub cast_frost_shield: fn(&mut World, CastCx) -> CastResult,
    pub cast_ice_spire: fn(&mut World, CastCx) -> CastResult,
    pub chain_frost_impact: fn(&mut World, Entity, TrackingProjectile),
    pub detach_chain_frost_lingers_on: fn(&mut World, Entity),
    pub frost_blast_at: fn(&mut World, Entity, usize, Vec2, Option<Entity>),
    pub is_own_ice_spire: fn(&World, Entity, Entity) -> bool,
    pub on_death_lich: fn(&mut World, Entity, Option<Entity>),
    pub pulse_frost_shield: fn(&mut World, Entity, Option<Entity>, i32),
    pub pulse_ice_spire: fn(&mut World, Entity, Option<Entity>, i32),
    pub sinister_gaze_begins: fn(&mut World, CastCx) -> CastResult,
    pub sinister_gaze_ends: fn(&mut World, Entity, Target),
    pub sinister_gaze_holds: fn(&mut World, Entity, Target) -> bool,
    pub tick_chain_frost_lingers: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_chain_frost(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lich.cast_chain_frost)(self, a0)
    }
    #[inline]
    pub fn cast_death_charge(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lich.cast_death_charge)(self, a0)
    }
    #[inline]
    pub fn cast_during_scepter_gaze(
        &mut self,
        a0: Entity,
        a1: crate::game::BookSlot,
        a2: Target,
        a3: &mut Vec<Event>,
    ) -> bool {
        (self.kits.lich.cast_during_scepter_gaze)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn cast_frost_blast(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lich.cast_frost_blast)(self, a0)
    }
    #[inline]
    pub fn cast_frost_shield(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lich.cast_frost_shield)(self, a0)
    }
    #[inline]
    pub fn cast_ice_spire(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lich.cast_ice_spire)(self, a0)
    }
    #[inline]
    pub fn chain_frost_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.lich.chain_frost_impact)(self, a0, a1)
    }
    #[inline]
    pub fn detach_chain_frost_lingers_on(&mut self, a0: Entity) {
        (self.kits.lich.detach_chain_frost_lingers_on)(self, a0)
    }
    #[inline]
    pub fn frost_blast_at(&mut self, a0: Entity, a1: usize, a2: Vec2, a3: Option<Entity>) {
        (self.kits.lich.frost_blast_at)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn is_own_ice_spire(&self, a0: Entity, a1: Entity) -> bool {
        (self.kits.lich.is_own_ice_spire)(self, a0, a1)
    }
    #[inline]
    pub fn on_death_lich(&mut self, a0: Entity, a1: Option<Entity>) {
        (self.kits.lich.on_death_lich)(self, a0, a1)
    }
    #[inline]
    pub fn pulse_frost_shield(&mut self, a0: Entity, a1: Option<Entity>, a2: i32) {
        (self.kits.lich.pulse_frost_shield)(self, a0, a1, a2)
    }
    #[inline]
    pub fn pulse_ice_spire(&mut self, a0: Entity, a1: Option<Entity>, a2: i32) {
        (self.kits.lich.pulse_ice_spire)(self, a0, a1, a2)
    }
    #[inline]
    pub fn sinister_gaze_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lich.sinister_gaze_begins)(self, a0)
    }
    #[inline]
    pub fn sinister_gaze_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.lich.sinister_gaze_ends)(self, a0, a1)
    }
    #[inline]
    pub fn sinister_gaze_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.lich.sinister_gaze_holds)(self, a0, a1)
    }
    #[inline]
    pub fn tick_chain_frost_lingers(&mut self) {
        (self.kits.lich.tick_chain_frost_lingers)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_chain_frost: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lich::cast_chain_frost` invoked with stub KitCalls")
    },
    cast_death_charge: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lich::cast_death_charge` invoked with stub KitCalls")
    },
    cast_during_scepter_gaze: |_: &mut World,
                               _: Entity,
                               _: crate::game::BookSlot,
                               _: Target,
                               _: &mut Vec<Event>|
     -> bool {
        panic!("kit call `lich::cast_during_scepter_gaze` invoked with stub KitCalls")
    },
    cast_frost_blast: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lich::cast_frost_blast` invoked with stub KitCalls")
    },
    cast_frost_shield: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lich::cast_frost_shield` invoked with stub KitCalls")
    },
    cast_ice_spire: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lich::cast_ice_spire` invoked with stub KitCalls")
    },
    chain_frost_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `lich::chain_frost_impact` invoked with stub KitCalls")
    },
    detach_chain_frost_lingers_on: |_: &mut World, _: Entity| {
        panic!("kit call `lich::detach_chain_frost_lingers_on` invoked with stub KitCalls")
    },
    frost_blast_at: |_: &mut World, _: Entity, _: usize, _: Vec2, _: Option<Entity>| {
        panic!("kit call `lich::frost_blast_at` invoked with stub KitCalls")
    },
    is_own_ice_spire: |_: &World, _: Entity, _: Entity| -> bool {
        panic!("kit call `lich::is_own_ice_spire` invoked with stub KitCalls")
    },
    on_death_lich: |_: &mut World, _: Entity, _: Option<Entity>| {
        panic!("kit call `lich::on_death_lich` invoked with stub KitCalls")
    },
    pulse_frost_shield: |_: &mut World, _: Entity, _: Option<Entity>, _: i32| {
        panic!("kit call `lich::pulse_frost_shield` invoked with stub KitCalls")
    },
    pulse_ice_spire: |_: &mut World, _: Entity, _: Option<Entity>, _: i32| {
        panic!("kit call `lich::pulse_ice_spire` invoked with stub KitCalls")
    },
    sinister_gaze_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lich::sinister_gaze_begins` invoked with stub KitCalls")
    },
    sinister_gaze_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `lich::sinister_gaze_ends` invoked with stub KitCalls")
    },
    sinister_gaze_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `lich::sinister_gaze_holds` invoked with stub KitCalls")
    },
    tick_chain_frost_lingers: |_: &mut World| {
        panic!("kit call `lich::tick_chain_frost_lingers` invoked with stub KitCalls")
    },
};
