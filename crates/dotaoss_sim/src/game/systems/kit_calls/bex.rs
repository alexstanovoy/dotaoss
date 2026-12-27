//! Generated `KitCalls` table and forwarders for `bex`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::{Target, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_bex_cosmic_horrors: fn(&mut World, CastCx) -> CastResult,
    pub cast_bex_eldritch_grasp: fn(&mut World, CastCx) -> CastResult,
    pub cast_bex_engorge: fn(&mut World, CastCx) -> CastResult,
    pub cast_bex_howling_mass: fn(&mut World, CastCx) -> CastResult,
    pub cast_bex_shriek: fn(&mut World, CastCx) -> CastResult,
    pub cast_bex_shriek_stop: fn(&mut World, CastCx) -> CastResult,
    pub cast_bex_tendril: fn(&mut World, CastCx) -> CastResult,
    pub cast_bex_tendril_strike: fn(&mut World, CastCx) -> CastResult,
    pub is_bex_howling_mass: fn(&World, Entity) -> bool,
    pub is_bex_shrieking: fn(&World, Entity) -> bool,
    pub on_attack_landed_bex: fn(&mut World, Entity, Entity),
    pub on_damage_bex: fn(&mut World, &[Landed]),
    pub on_death_bex: fn(&mut World, Entity),
    pub target_pos: fn(&World, Target) -> Option<Vec2>,
    pub teardown_bex: fn(&mut World, Entity, bool),
    pub tick_bex: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_bex_cosmic_horrors(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bex.cast_bex_cosmic_horrors)(self, a0)
    }
    #[inline]
    pub fn cast_bex_eldritch_grasp(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bex.cast_bex_eldritch_grasp)(self, a0)
    }
    #[inline]
    pub fn cast_bex_engorge(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bex.cast_bex_engorge)(self, a0)
    }
    #[inline]
    pub fn cast_bex_howling_mass(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bex.cast_bex_howling_mass)(self, a0)
    }
    #[inline]
    pub fn cast_bex_shriek(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bex.cast_bex_shriek)(self, a0)
    }
    #[inline]
    pub fn cast_bex_shriek_stop(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bex.cast_bex_shriek_stop)(self, a0)
    }
    #[inline]
    pub fn cast_bex_tendril(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bex.cast_bex_tendril)(self, a0)
    }
    #[inline]
    pub fn cast_bex_tendril_strike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bex.cast_bex_tendril_strike)(self, a0)
    }
    #[inline]
    pub fn is_bex_howling_mass(&self, a0: Entity) -> bool {
        (self.kits.bex.is_bex_howling_mass)(self, a0)
    }
    #[inline]
    pub fn is_bex_shrieking(&self, a0: Entity) -> bool {
        (self.kits.bex.is_bex_shrieking)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_bex(&mut self, a0: Entity, a1: Entity) {
        (self.kits.bex.on_attack_landed_bex)(self, a0, a1)
    }
    #[inline]
    pub fn on_damage_bex(&mut self, a0: &[Landed]) {
        (self.kits.bex.on_damage_bex)(self, a0)
    }
    #[inline]
    pub fn on_death_bex(&mut self, a0: Entity) {
        (self.kits.bex.on_death_bex)(self, a0)
    }
    #[inline]
    pub fn target_pos(&self, a0: Target) -> Option<Vec2> {
        (self.kits.bex.target_pos)(self, a0)
    }
    #[inline]
    pub fn teardown_bex(&mut self, a0: Entity, a1: bool) {
        (self.kits.bex.teardown_bex)(self, a0, a1)
    }
    #[inline]
    pub fn tick_bex(&mut self) {
        (self.kits.bex.tick_bex)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_bex_cosmic_horrors: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bex::cast_bex_cosmic_horrors` invoked with stub KitCalls")
    },
    cast_bex_eldritch_grasp: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bex::cast_bex_eldritch_grasp` invoked with stub KitCalls")
    },
    cast_bex_engorge: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bex::cast_bex_engorge` invoked with stub KitCalls")
    },
    cast_bex_howling_mass: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bex::cast_bex_howling_mass` invoked with stub KitCalls")
    },
    cast_bex_shriek: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bex::cast_bex_shriek` invoked with stub KitCalls")
    },
    cast_bex_shriek_stop: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bex::cast_bex_shriek_stop` invoked with stub KitCalls")
    },
    cast_bex_tendril: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bex::cast_bex_tendril` invoked with stub KitCalls")
    },
    cast_bex_tendril_strike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bex::cast_bex_tendril_strike` invoked with stub KitCalls")
    },
    is_bex_howling_mass: |_: &World, _: Entity| -> bool {
        panic!("kit call `bex::is_bex_howling_mass` invoked with stub KitCalls")
    },
    is_bex_shrieking: |_: &World, _: Entity| -> bool {
        panic!("kit call `bex::is_bex_shrieking` invoked with stub KitCalls")
    },
    on_attack_landed_bex: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `bex::on_attack_landed_bex` invoked with stub KitCalls")
    },
    on_damage_bex: |_: &mut World, _: &[Landed]| {
        panic!("kit call `bex::on_damage_bex` invoked with stub KitCalls")
    },
    on_death_bex: |_: &mut World, _: Entity| {
        panic!("kit call `bex::on_death_bex` invoked with stub KitCalls")
    },
    target_pos: |_: &World, _: Target| -> Option<Vec2> {
        panic!("kit call `bex::target_pos` invoked with stub KitCalls")
    },
    teardown_bex: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `bex::teardown_bex` invoked with stub KitCalls")
    },
    tick_bex: |_: &mut World| panic!("kit call `bex::tick_bex` invoked with stub KitCalls"),
};
