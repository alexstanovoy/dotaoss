//! Generated `KitCalls` table and forwarders for `razor`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::{AbilityId, EffectId};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_eye_of_the_storm: fn(&mut World, CastCx) -> CastResult,
    pub cast_plasma_field: fn(&mut World, CastCx) -> CastResult,
    pub cast_static_link: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_storm_surge: fn(&mut World, Entity, Entity),
    pub on_targeted_by_spell_storm_surge: fn(&mut World, crate::game::systems::cast::CastCommit),
    pub slow: fn(&mut World, Entity, Entity, AbilityId, EffectId, i32, u32),
    pub teardown_static_links: fn(&mut World, Entity, bool),
    pub tick_razor: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_eye_of_the_storm(&mut self, a0: CastCx) -> CastResult {
        (self.kits.razor.cast_eye_of_the_storm)(self, a0)
    }
    #[inline]
    pub fn cast_plasma_field(&mut self, a0: CastCx) -> CastResult {
        (self.kits.razor.cast_plasma_field)(self, a0)
    }
    #[inline]
    pub fn cast_static_link(&mut self, a0: CastCx) -> CastResult {
        (self.kits.razor.cast_static_link)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_storm_surge(&mut self, a0: Entity, a1: Entity) {
        (self.kits.razor.on_attack_landed_storm_surge)(self, a0, a1)
    }
    #[inline]
    pub fn on_targeted_by_spell_storm_surge(&mut self, a0: crate::game::systems::cast::CastCommit) {
        (self.kits.razor.on_targeted_by_spell_storm_surge)(self, a0)
    }
    #[inline]
    pub fn slow(&mut self, a0: Entity, a1: Entity, a2: AbilityId, a3: EffectId, a4: i32, a5: u32) {
        (self.kits.razor.slow)(self, a0, a1, a2, a3, a4, a5)
    }
    #[inline]
    pub fn teardown_static_links(&mut self, a0: Entity, a1: bool) {
        (self.kits.razor.teardown_static_links)(self, a0, a1)
    }
    #[inline]
    pub fn tick_razor(&mut self) {
        (self.kits.razor.tick_razor)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_eye_of_the_storm: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `razor::cast_eye_of_the_storm` invoked with stub KitCalls")
    },
    cast_plasma_field: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `razor::cast_plasma_field` invoked with stub KitCalls")
    },
    cast_static_link: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `razor::cast_static_link` invoked with stub KitCalls")
    },
    on_attack_landed_storm_surge: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `razor::on_attack_landed_storm_surge` invoked with stub KitCalls")
    },
    on_targeted_by_spell_storm_surge: |_: &mut World, _: crate::game::systems::cast::CastCommit| {
        panic!("kit call `razor::on_targeted_by_spell_storm_surge` invoked with stub KitCalls")
    },
    slow: |_: &mut World, _: Entity, _: Entity, _: AbilityId, _: EffectId, _: i32, _: u32| {
        panic!("kit call `razor::slow` invoked with stub KitCalls")
    },
    teardown_static_links: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `razor::teardown_static_links` invoked with stub KitCalls")
    },
    tick_razor: |_: &mut World| panic!("kit call `razor::tick_razor` invoked with stub KitCalls"),
};
