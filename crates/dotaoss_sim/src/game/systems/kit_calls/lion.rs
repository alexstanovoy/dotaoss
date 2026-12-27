//! Generated `KitCalls` table and forwarders for `lion`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub apply_earth_spike_hit: fn(&mut World, Entity, Entity, i32, u32),
    pub apply_finger_grace: fn(&mut World, Entity, Entity, u32),
    pub cast_earth_spike: fn(&mut World, CastCx) -> CastResult,
    pub cast_finger_of_death: fn(&mut World, CastCx) -> CastResult,
    pub cast_hex: fn(&mut World, CastCx) -> CastResult,
    pub cast_mana_drain: fn(&mut World, CastCx) -> CastResult,
    pub land_earth_spike_damage: fn(&mut World, Entity, Option<Entity>, i32, u32),
    pub mana_drain_ends: fn(&mut World, Entity, Target),
    pub mana_drain_holds: fn(&mut World, Entity, Target) -> bool,
    pub on_blocked_finger_of_death: fn(&mut World, CastCx),
    pub on_hero_death_lion: fn(&mut World, &crate::game::FallenBody, Option<Entity>, u16),
    pub on_hero_respawn_lion: fn(&mut World, usize),
    pub resolve_finger_of_death: fn(&mut World, Entity, Option<Entity>, i32, i32, u32),
}

impl World {
    #[inline]
    pub fn apply_earth_spike_hit(&mut self, a0: Entity, a1: Entity, a2: i32, a3: u32) {
        (self.kits.lion.apply_earth_spike_hit)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn apply_finger_grace(&mut self, a0: Entity, a1: Entity, a2: u32) {
        (self.kits.lion.apply_finger_grace)(self, a0, a1, a2)
    }
    #[inline]
    pub fn cast_earth_spike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lion.cast_earth_spike)(self, a0)
    }
    #[inline]
    pub fn cast_finger_of_death(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lion.cast_finger_of_death)(self, a0)
    }
    #[inline]
    pub fn cast_hex(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lion.cast_hex)(self, a0)
    }
    #[inline]
    pub fn cast_mana_drain(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lion.cast_mana_drain)(self, a0)
    }
    #[inline]
    pub fn land_earth_spike_damage(&mut self, a0: Entity, a1: Option<Entity>, a2: i32, a3: u32) {
        (self.kits.lion.land_earth_spike_damage)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn mana_drain_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.lion.mana_drain_ends)(self, a0, a1)
    }
    #[inline]
    pub fn mana_drain_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.lion.mana_drain_holds)(self, a0, a1)
    }
    #[inline]
    pub fn on_blocked_finger_of_death(&mut self, a0: CastCx) {
        (self.kits.lion.on_blocked_finger_of_death)(self, a0)
    }
    #[inline]
    pub fn on_hero_death_lion(
        &mut self,
        a0: &crate::game::FallenBody,
        a1: Option<Entity>,
        a2: u16,
    ) {
        (self.kits.lion.on_hero_death_lion)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_hero_respawn_lion(&mut self, a0: usize) {
        (self.kits.lion.on_hero_respawn_lion)(self, a0)
    }
    #[inline]
    pub fn resolve_finger_of_death(
        &mut self,
        a0: Entity,
        a1: Option<Entity>,
        a2: i32,
        a3: i32,
        a4: u32,
    ) {
        (self.kits.lion.resolve_finger_of_death)(self, a0, a1, a2, a3, a4)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    apply_earth_spike_hit: |_: &mut World, _: Entity, _: Entity, _: i32, _: u32| {
        panic!("kit call `lion::apply_earth_spike_hit` invoked with stub KitCalls")
    },
    apply_finger_grace: |_: &mut World, _: Entity, _: Entity, _: u32| {
        panic!("kit call `lion::apply_finger_grace` invoked with stub KitCalls")
    },
    cast_earth_spike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lion::cast_earth_spike` invoked with stub KitCalls")
    },
    cast_finger_of_death: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lion::cast_finger_of_death` invoked with stub KitCalls")
    },
    cast_hex: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lion::cast_hex` invoked with stub KitCalls")
    },
    cast_mana_drain: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lion::cast_mana_drain` invoked with stub KitCalls")
    },
    land_earth_spike_damage: |_: &mut World, _: Entity, _: Option<Entity>, _: i32, _: u32| {
        panic!("kit call `lion::land_earth_spike_damage` invoked with stub KitCalls")
    },
    mana_drain_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `lion::mana_drain_ends` invoked with stub KitCalls")
    },
    mana_drain_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `lion::mana_drain_holds` invoked with stub KitCalls")
    },
    on_blocked_finger_of_death: |_: &mut World, _: CastCx| {
        panic!("kit call `lion::on_blocked_finger_of_death` invoked with stub KitCalls")
    },
    on_hero_death_lion: |_: &mut World, _: &crate::game::FallenBody, _: Option<Entity>, _: u16| {
        panic!("kit call `lion::on_hero_death_lion` invoked with stub KitCalls")
    },
    on_hero_respawn_lion: |_: &mut World, _: usize| {
        panic!("kit call `lion::on_hero_respawn_lion` invoked with stub KitCalls")
    },
    resolve_finger_of_death: |_: &mut World,
                              _: Entity,
                              _: Option<Entity>,
                              _: i32,
                              _: i32,
                              _: u32| {
        panic!("kit call `lion::resolve_finger_of_death` invoked with stub KitCalls")
    },
};
