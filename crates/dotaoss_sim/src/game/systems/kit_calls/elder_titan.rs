//! Generated `KitCalls` table and forwarders for `elder_titan`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub astral_spirit_to_move: fn(&World, Entity) -> Option<Entity>,
    pub cast_ancestral_spirit: fn(&mut World, CastCx) -> CastResult,
    pub cast_earth_splitter: fn(&mut World, CastCx) -> CastResult,
    pub cast_echo_stomp: fn(&mut World, CastCx) -> CastResult,
    pub cast_move_spirit: fn(&mut World, CastCx) -> CastResult,
    pub cast_return_spirit: fn(&mut World, CastCx) -> CastResult,
    pub cleanup_elder_titan_entity: fn(&mut World, Entity, bool),
    pub echo_stomp_cancel: fn(&mut World, Entity, Target),
    pub echo_stomp_complete: fn(&mut World, Entity, Target),
    pub on_damage_elder_titan: fn(&mut World, &[Landed]),
    pub on_unit_death_elder_titan: fn(&mut World, Entity),
    pub tick_elder_titan: fn(&mut World),
}

impl World {
    #[inline]
    pub fn astral_spirit_to_move(&self, a0: Entity) -> Option<Entity> {
        (self.kits.elder_titan.astral_spirit_to_move)(self, a0)
    }
    #[inline]
    pub fn cast_ancestral_spirit(&mut self, a0: CastCx) -> CastResult {
        (self.kits.elder_titan.cast_ancestral_spirit)(self, a0)
    }
    #[inline]
    pub fn cast_earth_splitter(&mut self, a0: CastCx) -> CastResult {
        (self.kits.elder_titan.cast_earth_splitter)(self, a0)
    }
    #[inline]
    pub fn cast_echo_stomp(&mut self, a0: CastCx) -> CastResult {
        (self.kits.elder_titan.cast_echo_stomp)(self, a0)
    }
    #[inline]
    pub fn cast_move_spirit(&mut self, a0: CastCx) -> CastResult {
        (self.kits.elder_titan.cast_move_spirit)(self, a0)
    }
    #[inline]
    pub fn cast_return_spirit(&mut self, a0: CastCx) -> CastResult {
        (self.kits.elder_titan.cast_return_spirit)(self, a0)
    }
    #[inline]
    pub fn cleanup_elder_titan_entity(&mut self, a0: Entity, a1: bool) {
        (self.kits.elder_titan.cleanup_elder_titan_entity)(self, a0, a1)
    }
    #[inline]
    pub fn echo_stomp_cancel(&mut self, a0: Entity, a1: Target) {
        (self.kits.elder_titan.echo_stomp_cancel)(self, a0, a1)
    }
    #[inline]
    pub fn echo_stomp_complete(&mut self, a0: Entity, a1: Target) {
        (self.kits.elder_titan.echo_stomp_complete)(self, a0, a1)
    }
    #[inline]
    pub fn on_damage_elder_titan(&mut self, a0: &[Landed]) {
        (self.kits.elder_titan.on_damage_elder_titan)(self, a0)
    }
    #[inline]
    pub fn on_unit_death_elder_titan(&mut self, a0: Entity) {
        (self.kits.elder_titan.on_unit_death_elder_titan)(self, a0)
    }
    #[inline]
    pub fn tick_elder_titan(&mut self) {
        (self.kits.elder_titan.tick_elder_titan)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    astral_spirit_to_move: |_: &World, _: Entity| -> Option<Entity> {
        panic!("kit call `elder_titan::astral_spirit_to_move` invoked with stub KitCalls")
    },
    cast_ancestral_spirit: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `elder_titan::cast_ancestral_spirit` invoked with stub KitCalls")
    },
    cast_earth_splitter: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `elder_titan::cast_earth_splitter` invoked with stub KitCalls")
    },
    cast_echo_stomp: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `elder_titan::cast_echo_stomp` invoked with stub KitCalls")
    },
    cast_move_spirit: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `elder_titan::cast_move_spirit` invoked with stub KitCalls")
    },
    cast_return_spirit: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `elder_titan::cast_return_spirit` invoked with stub KitCalls")
    },
    cleanup_elder_titan_entity: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `elder_titan::cleanup_elder_titan_entity` invoked with stub KitCalls")
    },
    echo_stomp_cancel: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `elder_titan::echo_stomp_cancel` invoked with stub KitCalls")
    },
    echo_stomp_complete: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `elder_titan::echo_stomp_complete` invoked with stub KitCalls")
    },
    on_damage_elder_titan: |_: &mut World, _: &[Landed]| {
        panic!("kit call `elder_titan::on_damage_elder_titan` invoked with stub KitCalls")
    },
    on_unit_death_elder_titan: |_: &mut World, _: Entity| {
        panic!("kit call `elder_titan::on_unit_death_elder_titan` invoked with stub KitCalls")
    },
    tick_elder_titan: |_: &mut World| {
        panic!("kit call `elder_titan::tick_elder_titan` invoked with stub KitCalls")
    },
};
