//! Generated `KitCalls` table and forwarders for `necrophos`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Modifier, TrackingProjectile as Proj, World};
use dotaoss_proto::Vec2;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_death_pulse: fn(&mut World, CastCx) -> CastResult,
    pub cast_death_seeker: fn(&mut World, CastCx) -> CastResult,
    pub cast_ghost_shroud: fn(&mut World, CastCx) -> CastResult,
    pub cast_reapers_scythe: fn(&mut World, CastCx) -> CastResult,
    pub death_pulse_impact: fn(&mut World, Entity, Proj),
    pub death_seeker_impact: fn(&mut World, Entity, Entity, Entity, Vec2, u8, bool),
    pub on_death_necrophos:
        fn(&mut World, &crate::game::FallenBody, Option<Entity>, Option<(Entity, u8)>),
    pub release_death_seeker: fn(&mut World, Entity, Vec2),
    pub tick_heartstopper: fn(&mut World, Entity, Modifier),
    pub tick_necrophos: fn(&mut World),
    pub tick_reapers_scythe: fn(&mut World, Entity, Modifier),
}

impl World {
    #[inline]
    pub fn cast_death_pulse(&mut self, a0: CastCx) -> CastResult {
        (self.kits.necrophos.cast_death_pulse)(self, a0)
    }
    #[inline]
    pub fn cast_death_seeker(&mut self, a0: CastCx) -> CastResult {
        (self.kits.necrophos.cast_death_seeker)(self, a0)
    }
    #[inline]
    pub fn cast_ghost_shroud(&mut self, a0: CastCx) -> CastResult {
        (self.kits.necrophos.cast_ghost_shroud)(self, a0)
    }
    #[inline]
    pub fn cast_reapers_scythe(&mut self, a0: CastCx) -> CastResult {
        (self.kits.necrophos.cast_reapers_scythe)(self, a0)
    }
    #[inline]
    pub fn death_pulse_impact(&mut self, a0: Entity, a1: Proj) {
        (self.kits.necrophos.death_pulse_impact)(self, a0, a1)
    }
    #[inline]
    pub fn death_seeker_impact(
        &mut self,
        a0: Entity,
        a1: Entity,
        a2: Entity,
        a3: Vec2,
        a4: u8,
        a5: bool,
    ) {
        (self.kits.necrophos.death_seeker_impact)(self, a0, a1, a2, a3, a4, a5)
    }
    #[inline]
    pub fn on_death_necrophos(
        &mut self,
        a0: &crate::game::FallenBody,
        a1: Option<Entity>,
        a2: Option<(Entity, u8)>,
    ) {
        (self.kits.necrophos.on_death_necrophos)(self, a0, a1, a2)
    }
    #[inline]
    pub fn release_death_seeker(&mut self, a0: Entity, a1: Vec2) {
        (self.kits.necrophos.release_death_seeker)(self, a0, a1)
    }
    #[inline]
    pub fn tick_heartstopper(&mut self, a0: Entity, a1: Modifier) {
        (self.kits.necrophos.tick_heartstopper)(self, a0, a1)
    }
    #[inline]
    pub fn tick_necrophos(&mut self) {
        (self.kits.necrophos.tick_necrophos)(self)
    }
    #[inline]
    pub fn tick_reapers_scythe(&mut self, a0: Entity, a1: Modifier) {
        (self.kits.necrophos.tick_reapers_scythe)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_death_pulse: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `necrophos::cast_death_pulse` invoked with stub KitCalls")
    },
    cast_death_seeker: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `necrophos::cast_death_seeker` invoked with stub KitCalls")
    },
    cast_ghost_shroud: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `necrophos::cast_ghost_shroud` invoked with stub KitCalls")
    },
    cast_reapers_scythe: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `necrophos::cast_reapers_scythe` invoked with stub KitCalls")
    },
    death_pulse_impact: |_: &mut World, _: Entity, _: Proj| {
        panic!("kit call `necrophos::death_pulse_impact` invoked with stub KitCalls")
    },
    death_seeker_impact: |_: &mut World,
                          _: Entity,
                          _: Entity,
                          _: Entity,
                          _: Vec2,
                          _: u8,
                          _: bool| {
        panic!("kit call `necrophos::death_seeker_impact` invoked with stub KitCalls")
    },
    on_death_necrophos: |_: &mut World,
                         _: &crate::game::FallenBody,
                         _: Option<Entity>,
                         _: Option<(Entity, u8)>| {
        panic!("kit call `necrophos::on_death_necrophos` invoked with stub KitCalls")
    },
    release_death_seeker: |_: &mut World, _: Entity, _: Vec2| {
        panic!("kit call `necrophos::release_death_seeker` invoked with stub KitCalls")
    },
    tick_heartstopper: |_: &mut World, _: Entity, _: Modifier| {
        panic!("kit call `necrophos::tick_heartstopper` invoked with stub KitCalls")
    },
    tick_necrophos: |_: &mut World| {
        panic!("kit call `necrophos::tick_necrophos` invoked with stub KitCalls")
    },
    tick_reapers_scythe: |_: &mut World, _: Entity, _: Modifier| {
        panic!("kit call `necrophos::tick_reapers_scythe` invoked with stub KitCalls")
    },
};
