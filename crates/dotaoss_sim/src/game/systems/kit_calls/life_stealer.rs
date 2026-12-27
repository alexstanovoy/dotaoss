//! Generated `KitCalls` table and forwarders for `life_stealer`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::Fixed;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub active_feast_level: fn(&World, Entity) -> Option<usize>,
    pub allied_open_wounds_caster: fn(&World, Entity, Entity) -> Option<Entity>,
    pub cast_consume: fn(&mut World, CastCx) -> CastResult,
    pub cast_infest: fn(&mut World, CastCx) -> CastResult,
    pub cast_open_wounds: fn(&mut World, CastCx) -> CastResult,
    pub cast_rage: fn(&mut World, CastCx) -> CastResult,
    pub feast_attack_target: fn(&World, Entity, Entity) -> bool,
    pub on_attack_landed_life_stealer: fn(&mut World, Entity, Entity, Fixed),
    pub on_damage_landed_open_wounds: fn(&mut World, &[Landed]),
    pub on_unit_death_life_stealer: fn(&mut World, &crate::game::FallenBody, Option<Entity>),
    pub teardown_life_stealer: fn(&mut World, Entity, bool),
    pub tick_life_stealer: fn(&mut World),
}

impl World {
    #[inline]
    pub fn active_feast_level(&self, a0: Entity) -> Option<usize> {
        (self.kits.life_stealer.active_feast_level)(self, a0)
    }
    #[inline]
    pub fn allied_open_wounds_caster(&self, a0: Entity, a1: Entity) -> Option<Entity> {
        (self.kits.life_stealer.allied_open_wounds_caster)(self, a0, a1)
    }
    #[inline]
    pub fn cast_consume(&mut self, a0: CastCx) -> CastResult {
        (self.kits.life_stealer.cast_consume)(self, a0)
    }
    #[inline]
    pub fn cast_infest(&mut self, a0: CastCx) -> CastResult {
        (self.kits.life_stealer.cast_infest)(self, a0)
    }
    #[inline]
    pub fn cast_open_wounds(&mut self, a0: CastCx) -> CastResult {
        (self.kits.life_stealer.cast_open_wounds)(self, a0)
    }
    #[inline]
    pub fn cast_rage(&mut self, a0: CastCx) -> CastResult {
        (self.kits.life_stealer.cast_rage)(self, a0)
    }
    #[inline]
    pub fn feast_attack_target(&self, a0: Entity, a1: Entity) -> bool {
        (self.kits.life_stealer.feast_attack_target)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_life_stealer(&mut self, a0: Entity, a1: Entity, a2: Fixed) {
        (self.kits.life_stealer.on_attack_landed_life_stealer)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_damage_landed_open_wounds(&mut self, a0: &[Landed]) {
        (self.kits.life_stealer.on_damage_landed_open_wounds)(self, a0)
    }
    #[inline]
    pub fn on_unit_death_life_stealer(&mut self, a0: &crate::game::FallenBody, a1: Option<Entity>) {
        (self.kits.life_stealer.on_unit_death_life_stealer)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_life_stealer(&mut self, a0: Entity, a1: bool) {
        (self.kits.life_stealer.teardown_life_stealer)(self, a0, a1)
    }
    #[inline]
    pub fn tick_life_stealer(&mut self) {
        (self.kits.life_stealer.tick_life_stealer)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    active_feast_level: |_: &World, _: Entity| -> Option<usize> {
        panic!("kit call `life_stealer::active_feast_level` invoked with stub KitCalls")
    },
    allied_open_wounds_caster: |_: &World, _: Entity, _: Entity| -> Option<Entity> {
        panic!("kit call `life_stealer::allied_open_wounds_caster` invoked with stub KitCalls")
    },
    cast_consume: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `life_stealer::cast_consume` invoked with stub KitCalls")
    },
    cast_infest: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `life_stealer::cast_infest` invoked with stub KitCalls")
    },
    cast_open_wounds: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `life_stealer::cast_open_wounds` invoked with stub KitCalls")
    },
    cast_rage: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `life_stealer::cast_rage` invoked with stub KitCalls")
    },
    feast_attack_target: |_: &World, _: Entity, _: Entity| -> bool {
        panic!("kit call `life_stealer::feast_attack_target` invoked with stub KitCalls")
    },
    on_attack_landed_life_stealer: |_: &mut World, _: Entity, _: Entity, _: Fixed| {
        panic!("kit call `life_stealer::on_attack_landed_life_stealer` invoked with stub KitCalls")
    },
    on_damage_landed_open_wounds: |_: &mut World, _: &[Landed]| {
        panic!("kit call `life_stealer::on_damage_landed_open_wounds` invoked with stub KitCalls")
    },
    on_unit_death_life_stealer: |_: &mut World, _: &crate::game::FallenBody, _: Option<Entity>| {
        panic!("kit call `life_stealer::on_unit_death_life_stealer` invoked with stub KitCalls")
    },
    teardown_life_stealer: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `life_stealer::teardown_life_stealer` invoked with stub KitCalls")
    },
    tick_life_stealer: |_: &mut World| {
        panic!("kit call `life_stealer::tick_life_stealer` invoked with stub KitCalls")
    },
};
