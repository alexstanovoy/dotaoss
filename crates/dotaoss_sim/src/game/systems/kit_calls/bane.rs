//! Generated `KitCalls` table and forwarders for `bane`.

use crate::engine::Entity;
use crate::game::systems::bane::FiendsGripEntry;
use crate::game::{CastCx, CastResult, Landed, Modifier, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub award_terrors: fn(&mut World, &crate::game::FallenBody, Option<Entity>),
    pub cast_brain_sap: fn(&mut World, CastCx) -> CastResult,
    pub cast_enfeeble: fn(&mut World, CastCx) -> CastResult,
    pub cast_nightmare: fn(&mut World, CastCx) -> CastResult,
    pub cast_nightmare_end: fn(&mut World, CastCx) -> CastResult,
    pub fiends_grip_begins: fn(&mut World, CastCx) -> CastResult,
    pub fiends_grip_during: fn(&mut World, Entity, Target) -> bool,
    pub fiends_grip_ends: fn(&mut World, Entity, Target),
    pub nightmare_on: fn(&World, Entity) -> Option<&Modifier>,
    pub on_damage_bane: fn(&mut World, &[Landed]),
    pub react_to_nightmare_hits: fn(&mut World, &[Landed]),
    pub reflect_nightmare: fn(&mut World, Entity, Entity, u8, Target),
    pub release_grip: fn(&mut World, &FiendsGripEntry),
    pub remove_nightmare_invulnerability: fn(&mut World, Entity, Option<Entity>),
    pub teardown_bane: fn(&mut World, Entity, bool),
    pub tick_bane: fn(&mut World),
    pub tick_nightmare: fn(&mut World, Entity, &Modifier),
}

impl World {
    #[inline]
    pub fn award_terrors(&mut self, a0: &crate::game::FallenBody, a1: Option<Entity>) {
        (self.kits.bane.award_terrors)(self, a0, a1)
    }
    #[inline]
    pub fn cast_brain_sap(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bane.cast_brain_sap)(self, a0)
    }
    #[inline]
    pub fn cast_enfeeble(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bane.cast_enfeeble)(self, a0)
    }
    #[inline]
    pub fn cast_nightmare(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bane.cast_nightmare)(self, a0)
    }
    #[inline]
    pub fn cast_nightmare_end(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bane.cast_nightmare_end)(self, a0)
    }
    #[inline]
    pub fn fiends_grip_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bane.fiends_grip_begins)(self, a0)
    }
    #[inline]
    pub fn fiends_grip_during(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.bane.fiends_grip_during)(self, a0, a1)
    }
    #[inline]
    pub fn fiends_grip_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.bane.fiends_grip_ends)(self, a0, a1)
    }
    #[inline]
    pub fn nightmare_on(&self, a0: Entity) -> Option<&Modifier> {
        (self.kits.bane.nightmare_on)(self, a0)
    }
    #[inline]
    pub fn on_damage_bane(&mut self, a0: &[Landed]) {
        (self.kits.bane.on_damage_bane)(self, a0)
    }
    #[inline]
    pub fn react_to_nightmare_hits(&mut self, a0: &[Landed]) {
        (self.kits.bane.react_to_nightmare_hits)(self, a0)
    }
    #[inline]
    pub fn reflect_nightmare(&mut self, a0: Entity, a1: Entity, a2: u8, a3: Target) {
        (self.kits.bane.reflect_nightmare)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn release_grip(&mut self, a0: &FiendsGripEntry) {
        (self.kits.bane.release_grip)(self, a0)
    }
    #[inline]
    pub fn remove_nightmare_invulnerability(&mut self, a0: Entity, a1: Option<Entity>) {
        (self.kits.bane.remove_nightmare_invulnerability)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_bane(&mut self, a0: Entity, a1: bool) {
        (self.kits.bane.teardown_bane)(self, a0, a1)
    }
    #[inline]
    pub fn tick_bane(&mut self) {
        (self.kits.bane.tick_bane)(self)
    }
    #[inline]
    pub fn tick_nightmare(&mut self, a0: Entity, a1: &Modifier) {
        (self.kits.bane.tick_nightmare)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    award_terrors: |_: &mut World, _: &crate::game::FallenBody, _: Option<Entity>| {
        panic!("kit call `bane::award_terrors` invoked with stub KitCalls")
    },
    cast_brain_sap: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bane::cast_brain_sap` invoked with stub KitCalls")
    },
    cast_enfeeble: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bane::cast_enfeeble` invoked with stub KitCalls")
    },
    cast_nightmare: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bane::cast_nightmare` invoked with stub KitCalls")
    },
    cast_nightmare_end: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bane::cast_nightmare_end` invoked with stub KitCalls")
    },
    fiends_grip_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bane::fiends_grip_begins` invoked with stub KitCalls")
    },
    fiends_grip_during: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `bane::fiends_grip_during` invoked with stub KitCalls")
    },
    fiends_grip_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `bane::fiends_grip_ends` invoked with stub KitCalls")
    },
    nightmare_on: |_: &World, _: Entity| -> Option<&Modifier> {
        panic!("kit call `bane::nightmare_on` invoked with stub KitCalls")
    },
    on_damage_bane: |_: &mut World, _: &[Landed]| {
        panic!("kit call `bane::on_damage_bane` invoked with stub KitCalls")
    },
    react_to_nightmare_hits: |_: &mut World, _: &[Landed]| {
        panic!("kit call `bane::react_to_nightmare_hits` invoked with stub KitCalls")
    },
    reflect_nightmare: |_: &mut World, _: Entity, _: Entity, _: u8, _: Target| {
        panic!("kit call `bane::reflect_nightmare` invoked with stub KitCalls")
    },
    release_grip: |_: &mut World, _: &FiendsGripEntry| {
        panic!("kit call `bane::release_grip` invoked with stub KitCalls")
    },
    remove_nightmare_invulnerability: |_: &mut World, _: Entity, _: Option<Entity>| {
        panic!("kit call `bane::remove_nightmare_invulnerability` invoked with stub KitCalls")
    },
    teardown_bane: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `bane::teardown_bane` invoked with stub KitCalls")
    },
    tick_bane: |_: &mut World| panic!("kit call `bane::tick_bane` invoked with stub KitCalls"),
    tick_nightmare: |_: &mut World, _: Entity, _: &Modifier| {
        panic!("kit call `bane::tick_nightmare` invoked with stub KitCalls")
    },
};
