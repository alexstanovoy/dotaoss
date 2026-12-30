//! Generated `KitCalls` table and forwarders for `undying`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub adjust_respawn_ceaseless_dirge: fn(&mut World, Entity, usize, u32) -> (u32, bool),
    pub cast_decay: fn(&mut World, CastCx) -> CastResult,
    pub cast_flesh_golem: fn(&mut World, CastCx) -> CastResult,
    pub cast_soul_rip: fn(&mut World, CastCx) -> CastResult,
    pub cast_tombstone: fn(&mut World, CastCx) -> CastResult,
    pub cast_undying_bite: fn(&mut World, CastCx) -> CastResult,
    pub mark_ceaseless_dirge_pending: fn(&mut World, Entity, u32),
    pub on_attack_landed_undying: fn(&mut World, Entity, Entity),
    pub on_damage_undying_bite: fn(&mut World, &[Landed]),
    pub on_death_undying: fn(&mut World, Entity),
    pub on_hero_respawn_undying: fn(&mut World, usize),
    pub tick_undying: fn(&mut World, bool),
}

impl World {
    #[inline]
    pub fn adjust_respawn_ceaseless_dirge(
        &mut self,
        a0: Entity,
        a1: usize,
        a2: u32,
    ) -> (u32, bool) {
        (self.kits.undying.adjust_respawn_ceaseless_dirge)(self, a0, a1, a2)
    }
    #[inline]
    pub fn cast_decay(&mut self, a0: CastCx) -> CastResult {
        (self.kits.undying.cast_decay)(self, a0)
    }
    #[inline]
    pub fn cast_flesh_golem(&mut self, a0: CastCx) -> CastResult {
        (self.kits.undying.cast_flesh_golem)(self, a0)
    }
    #[inline]
    pub fn cast_soul_rip(&mut self, a0: CastCx) -> CastResult {
        (self.kits.undying.cast_soul_rip)(self, a0)
    }
    #[inline]
    pub fn cast_tombstone(&mut self, a0: CastCx) -> CastResult {
        (self.kits.undying.cast_tombstone)(self, a0)
    }
    #[inline]
    pub fn cast_undying_bite(&mut self, a0: CastCx) -> CastResult {
        (self.kits.undying.cast_undying_bite)(self, a0)
    }
    #[inline]
    pub fn mark_ceaseless_dirge_pending(&mut self, a0: Entity, a1: u32) {
        (self.kits.undying.mark_ceaseless_dirge_pending)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_undying(&mut self, a0: Entity, a1: Entity) {
        (self.kits.undying.on_attack_landed_undying)(self, a0, a1)
    }
    #[inline]
    pub fn on_damage_undying_bite(&mut self, a0: &[Landed]) {
        (self.kits.undying.on_damage_undying_bite)(self, a0)
    }
    #[inline]
    pub fn on_death_undying(&mut self, a0: Entity) {
        (self.kits.undying.on_death_undying)(self, a0)
    }
    #[inline]
    pub fn on_hero_respawn_undying(&mut self, a0: usize) {
        (self.kits.undying.on_hero_respawn_undying)(self, a0)
    }
    #[inline]
    pub fn tick_undying(&mut self, a0: bool) {
        (self.kits.undying.tick_undying)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    adjust_respawn_ceaseless_dirge: |_: &mut World, _: Entity, _: usize, _: u32| -> (u32, bool) {
        panic!("kit call `undying::adjust_respawn_ceaseless_dirge` invoked with stub KitCalls")
    },
    cast_decay: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `undying::cast_decay` invoked with stub KitCalls")
    },
    cast_flesh_golem: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `undying::cast_flesh_golem` invoked with stub KitCalls")
    },
    cast_soul_rip: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `undying::cast_soul_rip` invoked with stub KitCalls")
    },
    cast_tombstone: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `undying::cast_tombstone` invoked with stub KitCalls")
    },
    cast_undying_bite: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `undying::cast_undying_bite` invoked with stub KitCalls")
    },
    mark_ceaseless_dirge_pending: |_: &mut World, _: Entity, _: u32| {
        panic!("kit call `undying::mark_ceaseless_dirge_pending` invoked with stub KitCalls")
    },
    on_attack_landed_undying: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `undying::on_attack_landed_undying` invoked with stub KitCalls")
    },
    on_damage_undying_bite: |_: &mut World, _: &[Landed]| {
        panic!("kit call `undying::on_damage_undying_bite` invoked with stub KitCalls")
    },
    on_death_undying: |_: &mut World, _: Entity| {
        panic!("kit call `undying::on_death_undying` invoked with stub KitCalls")
    },
    on_hero_respawn_undying: |_: &mut World, _: usize| {
        panic!("kit call `undying::on_hero_respawn_undying` invoked with stub KitCalls")
    },
    tick_undying: |_: &mut World, _: bool| {
        panic!("kit call `undying::tick_undying` invoked with stub KitCalls")
    },
};
