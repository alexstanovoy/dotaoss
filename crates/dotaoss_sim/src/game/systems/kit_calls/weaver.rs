//! Generated `KitCalls` table and forwarders for `weaver`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::AbilityId as Ab;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub apply_time_lapse_to: fn(&mut World, Entity),
    pub cast_geminate_attack: fn(&mut World, CastCx) -> CastResult,
    pub cast_shukuchi: fn(&mut World, CastCx) -> CastResult,
    pub cast_the_swarm: fn(&mut World, CastCx) -> CastResult,
    pub cast_time_lapse: fn(&mut World, CastCx) -> CastResult,
    pub cast_time_lapse_ally: fn(&mut World, CastCx) -> CastResult,
    pub on_ability_cast_weaver: fn(&mut World, Entity, Ab),
    pub on_attack_launched_weaver: fn(&mut World, Entity, Entity),
    pub on_damage_weaver: fn(&mut World, &[Landed]),
    pub teardown_weaver: fn(&mut World, Entity, bool),
    pub tick_weaver: fn(&mut World),
}

impl World {
    #[inline]
    pub fn apply_time_lapse_to(&mut self, a0: Entity) {
        (self.kits.weaver.apply_time_lapse_to)(self, a0)
    }
    #[inline]
    pub fn cast_geminate_attack(&mut self, a0: CastCx) -> CastResult {
        (self.kits.weaver.cast_geminate_attack)(self, a0)
    }
    #[inline]
    pub fn cast_shukuchi(&mut self, a0: CastCx) -> CastResult {
        (self.kits.weaver.cast_shukuchi)(self, a0)
    }
    #[inline]
    pub fn cast_the_swarm(&mut self, a0: CastCx) -> CastResult {
        (self.kits.weaver.cast_the_swarm)(self, a0)
    }
    #[inline]
    pub fn cast_time_lapse(&mut self, a0: CastCx) -> CastResult {
        (self.kits.weaver.cast_time_lapse)(self, a0)
    }
    #[inline]
    pub fn cast_time_lapse_ally(&mut self, a0: CastCx) -> CastResult {
        (self.kits.weaver.cast_time_lapse_ally)(self, a0)
    }
    #[inline]
    pub fn on_ability_cast_weaver(&mut self, a0: Entity, a1: Ab) {
        (self.kits.weaver.on_ability_cast_weaver)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_launched_weaver(&mut self, a0: Entity, a1: Entity) {
        (self.kits.weaver.on_attack_launched_weaver)(self, a0, a1)
    }
    #[inline]
    pub fn on_damage_weaver(&mut self, a0: &[Landed]) {
        (self.kits.weaver.on_damage_weaver)(self, a0)
    }
    #[inline]
    pub fn teardown_weaver(&mut self, a0: Entity, a1: bool) {
        (self.kits.weaver.teardown_weaver)(self, a0, a1)
    }
    #[inline]
    pub fn tick_weaver(&mut self) {
        (self.kits.weaver.tick_weaver)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    apply_time_lapse_to: |_: &mut World, _: Entity| {
        panic!("kit call `weaver::apply_time_lapse_to` invoked with stub KitCalls")
    },
    cast_geminate_attack: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `weaver::cast_geminate_attack` invoked with stub KitCalls")
    },
    cast_shukuchi: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `weaver::cast_shukuchi` invoked with stub KitCalls")
    },
    cast_the_swarm: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `weaver::cast_the_swarm` invoked with stub KitCalls")
    },
    cast_time_lapse: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `weaver::cast_time_lapse` invoked with stub KitCalls")
    },
    cast_time_lapse_ally: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `weaver::cast_time_lapse_ally` invoked with stub KitCalls")
    },
    on_ability_cast_weaver: |_: &mut World, _: Entity, _: Ab| {
        panic!("kit call `weaver::on_ability_cast_weaver` invoked with stub KitCalls")
    },
    on_attack_launched_weaver: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `weaver::on_attack_launched_weaver` invoked with stub KitCalls")
    },
    on_damage_weaver: |_: &mut World, _: &[Landed]| {
        panic!("kit call `weaver::on_damage_weaver` invoked with stub KitCalls")
    },
    teardown_weaver: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `weaver::teardown_weaver` invoked with stub KitCalls")
    },
    tick_weaver: |_: &mut World| {
        panic!("kit call `weaver::tick_weaver` invoked with stub KitCalls")
    },
};
