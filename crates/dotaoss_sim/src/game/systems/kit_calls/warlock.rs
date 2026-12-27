//! Generated `KitCalls` table and forwarders for `warlock`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, Modifier, World};
use dotaoss_proto::{Target, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_chaotic_offering: fn(&mut World, CastCx) -> CastResult,
    pub cast_fatal_bonds: fn(&mut World, CastCx) -> CastResult,
    pub cast_shadow_word: fn(&mut World, CastCx) -> CastResult,
    pub land_chaotic_offering: fn(&mut World, Entity, usize, Vec2, i32, u32),
    pub on_attack_landed_warlock: fn(&mut World, Entity, Entity, i32),
    pub on_damage_warlock: fn(&mut World, &[Landed]),
    pub on_unit_death_warlock: fn(&mut World, Entity, &crate::game::systems::fight::FallCredit),
    pub on_warlock_imp_lapsed: fn(&mut World, Entity),
    pub pulse_shadow_word: fn(&mut World, Entity, &Modifier, u32),
    pub tick_warlock: fn(&mut World),
    pub upheaval_begins: fn(&mut World, CastCx) -> CastResult,
    pub upheaval_ends: fn(&mut World, Entity, Target),
    pub upheaval_holds: fn(&mut World, Entity, Target) -> bool,
}

impl World {
    #[inline]
    pub fn cast_chaotic_offering(&mut self, a0: CastCx) -> CastResult {
        (self.kits.warlock.cast_chaotic_offering)(self, a0)
    }
    #[inline]
    pub fn cast_fatal_bonds(&mut self, a0: CastCx) -> CastResult {
        (self.kits.warlock.cast_fatal_bonds)(self, a0)
    }
    #[inline]
    pub fn cast_shadow_word(&mut self, a0: CastCx) -> CastResult {
        (self.kits.warlock.cast_shadow_word)(self, a0)
    }
    #[inline]
    pub fn land_chaotic_offering(&mut self, a0: Entity, a1: usize, a2: Vec2, a3: i32, a4: u32) {
        (self.kits.warlock.land_chaotic_offering)(self, a0, a1, a2, a3, a4)
    }
    #[inline]
    pub fn on_attack_landed_warlock(&mut self, a0: Entity, a1: Entity, a2: i32) {
        (self.kits.warlock.on_attack_landed_warlock)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_damage_warlock(&mut self, a0: &[Landed]) {
        (self.kits.warlock.on_damage_warlock)(self, a0)
    }
    #[inline]
    pub fn on_unit_death_warlock(
        &mut self,
        a0: Entity,
        a1: &crate::game::systems::fight::FallCredit,
    ) {
        (self.kits.warlock.on_unit_death_warlock)(self, a0, a1)
    }
    #[inline]
    pub fn on_warlock_imp_lapsed(&mut self, a0: Entity) {
        (self.kits.warlock.on_warlock_imp_lapsed)(self, a0)
    }
    #[inline]
    pub fn pulse_shadow_word(&mut self, a0: Entity, a1: &Modifier, a2: u32) {
        (self.kits.warlock.pulse_shadow_word)(self, a0, a1, a2)
    }
    #[inline]
    pub fn tick_warlock(&mut self) {
        (self.kits.warlock.tick_warlock)(self)
    }
    #[inline]
    pub fn upheaval_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.warlock.upheaval_begins)(self, a0)
    }
    #[inline]
    pub fn upheaval_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.warlock.upheaval_ends)(self, a0, a1)
    }
    #[inline]
    pub fn upheaval_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.warlock.upheaval_holds)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_chaotic_offering: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `warlock::cast_chaotic_offering` invoked with stub KitCalls")
    },
    cast_fatal_bonds: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `warlock::cast_fatal_bonds` invoked with stub KitCalls")
    },
    cast_shadow_word: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `warlock::cast_shadow_word` invoked with stub KitCalls")
    },
    land_chaotic_offering: |_: &mut World, _: Entity, _: usize, _: Vec2, _: i32, _: u32| {
        panic!("kit call `warlock::land_chaotic_offering` invoked with stub KitCalls")
    },
    on_attack_landed_warlock: |_: &mut World, _: Entity, _: Entity, _: i32| {
        panic!("kit call `warlock::on_attack_landed_warlock` invoked with stub KitCalls")
    },
    on_damage_warlock: |_: &mut World, _: &[Landed]| {
        panic!("kit call `warlock::on_damage_warlock` invoked with stub KitCalls")
    },
    on_unit_death_warlock:
        |_: &mut World, _: Entity, _: &crate::game::systems::fight::FallCredit| {
            panic!("kit call `warlock::on_unit_death_warlock` invoked with stub KitCalls")
        },
    on_warlock_imp_lapsed: |_: &mut World, _: Entity| {
        panic!("kit call `warlock::on_warlock_imp_lapsed` invoked with stub KitCalls")
    },
    pulse_shadow_word: |_: &mut World, _: Entity, _: &Modifier, _: u32| {
        panic!("kit call `warlock::pulse_shadow_word` invoked with stub KitCalls")
    },
    tick_warlock: |_: &mut World| {
        panic!("kit call `warlock::tick_warlock` invoked with stub KitCalls")
    },
    upheaval_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `warlock::upheaval_begins` invoked with stub KitCalls")
    },
    upheaval_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `warlock::upheaval_ends` invoked with stub KitCalls")
    },
    upheaval_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `warlock::upheaval_holds` invoked with stub KitCalls")
    },
};
