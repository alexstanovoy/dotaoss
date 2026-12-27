//! Generated `KitCalls` table and forwarders for `ringmaster`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_escape_act: fn(&mut World, CastCx) -> CastResult,
    pub cast_funhouse_mirror: fn(&mut World, CastCx) -> CastResult,
    pub cast_impalement_arts: fn(&mut World, CastCx) -> CastResult,
    pub cast_spotlight: fn(&mut World, CastCx) -> CastResult,
    pub cast_strongman_tonic: fn(&mut World, CastCx) -> CastResult,
    pub cast_summon_unicycle: fn(&mut World, CastCx) -> CastResult,
    pub cast_tame_the_beasts_crack: fn(&mut World, CastCx) -> CastResult,
    pub cast_wheel_of_wonder: fn(&mut World, CastCx) -> CastResult,
    pub cast_whoopee_cushion: fn(&mut World, CastCx) -> CastResult,
    pub on_damage_ringmaster: fn(&mut World, Entity, Option<Entity>, i32),
    pub on_hero_death_ringmaster: fn(&mut World, &crate::game::FallenBody),
    pub tame_the_beasts_begins: fn(&mut World, CastCx) -> CastResult,
    pub tame_the_beasts_completes: fn(&mut World, Entity, Target),
    pub tame_the_beasts_ends: fn(&mut World, Entity, Target),
    pub tame_the_beasts_holds: fn(&mut World, Entity, Target) -> bool,
    pub teardown_ringmaster: fn(&mut World, Entity, bool),
    pub tick_ringmaster: fn(&mut World),
    pub track_strongman_tonic: fn(&mut World, Entity, Entity, dotaoss_core::DeltaModifier),
}

impl World {
    #[inline]
    pub fn cast_escape_act(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ringmaster.cast_escape_act)(self, a0)
    }
    #[inline]
    pub fn cast_funhouse_mirror(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ringmaster.cast_funhouse_mirror)(self, a0)
    }
    #[inline]
    pub fn cast_impalement_arts(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ringmaster.cast_impalement_arts)(self, a0)
    }
    #[inline]
    pub fn cast_spotlight(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ringmaster.cast_spotlight)(self, a0)
    }
    #[inline]
    pub fn cast_strongman_tonic(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ringmaster.cast_strongman_tonic)(self, a0)
    }
    #[inline]
    pub fn cast_summon_unicycle(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ringmaster.cast_summon_unicycle)(self, a0)
    }
    #[inline]
    pub fn cast_tame_the_beasts_crack(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ringmaster.cast_tame_the_beasts_crack)(self, a0)
    }
    #[inline]
    pub fn cast_wheel_of_wonder(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ringmaster.cast_wheel_of_wonder)(self, a0)
    }
    #[inline]
    pub fn cast_whoopee_cushion(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ringmaster.cast_whoopee_cushion)(self, a0)
    }
    #[inline]
    pub fn on_damage_ringmaster(&mut self, a0: Entity, a1: Option<Entity>, a2: i32) {
        (self.kits.ringmaster.on_damage_ringmaster)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_hero_death_ringmaster(&mut self, a0: &crate::game::FallenBody) {
        (self.kits.ringmaster.on_hero_death_ringmaster)(self, a0)
    }
    #[inline]
    pub fn tame_the_beasts_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.ringmaster.tame_the_beasts_begins)(self, a0)
    }
    #[inline]
    pub fn tame_the_beasts_completes(&mut self, a0: Entity, a1: Target) {
        (self.kits.ringmaster.tame_the_beasts_completes)(self, a0, a1)
    }
    #[inline]
    pub fn tame_the_beasts_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.ringmaster.tame_the_beasts_ends)(self, a0, a1)
    }
    #[inline]
    pub fn tame_the_beasts_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.ringmaster.tame_the_beasts_holds)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_ringmaster(&mut self, a0: Entity, a1: bool) {
        (self.kits.ringmaster.teardown_ringmaster)(self, a0, a1)
    }
    #[inline]
    pub fn tick_ringmaster(&mut self) {
        (self.kits.ringmaster.tick_ringmaster)(self)
    }
    #[inline]
    pub fn track_strongman_tonic(
        &mut self,
        a0: Entity,
        a1: Entity,
        a2: dotaoss_core::DeltaModifier,
    ) {
        (self.kits.ringmaster.track_strongman_tonic)(self, a0, a1, a2)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_escape_act: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ringmaster::cast_escape_act` invoked with stub KitCalls")
    },
    cast_funhouse_mirror: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ringmaster::cast_funhouse_mirror` invoked with stub KitCalls")
    },
    cast_impalement_arts: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ringmaster::cast_impalement_arts` invoked with stub KitCalls")
    },
    cast_spotlight: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ringmaster::cast_spotlight` invoked with stub KitCalls")
    },
    cast_strongman_tonic: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ringmaster::cast_strongman_tonic` invoked with stub KitCalls")
    },
    cast_summon_unicycle: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ringmaster::cast_summon_unicycle` invoked with stub KitCalls")
    },
    cast_tame_the_beasts_crack: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ringmaster::cast_tame_the_beasts_crack` invoked with stub KitCalls")
    },
    cast_wheel_of_wonder: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ringmaster::cast_wheel_of_wonder` invoked with stub KitCalls")
    },
    cast_whoopee_cushion: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ringmaster::cast_whoopee_cushion` invoked with stub KitCalls")
    },
    on_damage_ringmaster: |_: &mut World, _: Entity, _: Option<Entity>, _: i32| {
        panic!("kit call `ringmaster::on_damage_ringmaster` invoked with stub KitCalls")
    },
    on_hero_death_ringmaster: |_: &mut World, _: &crate::game::FallenBody| {
        panic!("kit call `ringmaster::on_hero_death_ringmaster` invoked with stub KitCalls")
    },
    tame_the_beasts_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `ringmaster::tame_the_beasts_begins` invoked with stub KitCalls")
    },
    tame_the_beasts_completes: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `ringmaster::tame_the_beasts_completes` invoked with stub KitCalls")
    },
    tame_the_beasts_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `ringmaster::tame_the_beasts_ends` invoked with stub KitCalls")
    },
    tame_the_beasts_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `ringmaster::tame_the_beasts_holds` invoked with stub KitCalls")
    },
    teardown_ringmaster: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `ringmaster::teardown_ringmaster` invoked with stub KitCalls")
    },
    tick_ringmaster: |_: &mut World| {
        panic!("kit call `ringmaster::tick_ringmaster` invoked with stub KitCalls")
    },
    track_strongman_tonic: |_: &mut World, _: Entity, _: Entity, _: dotaoss_core::DeltaModifier| {
        panic!("kit call `ringmaster::track_strongman_tonic` invoked with stub KitCalls")
    },
};
