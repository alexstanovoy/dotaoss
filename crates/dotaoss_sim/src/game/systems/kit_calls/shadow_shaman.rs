//! Generated `KitCalls` table and forwarders for `shadow_shaman`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::{Fixed, Target};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_ether_shock: fn(&mut World, CastCx) -> CastResult,
    pub cast_mass_serpent_ward: fn(&mut World, CastCx) -> CastResult,
    pub cast_shadow_shaman_voodoo: fn(&mut World, CastCx) -> CastResult,
    pub cast_urnaconda: fn(&mut World, CastCx) -> CastResult,
    pub fire_serpent_ward_split_shots:
        fn(&mut World, Entity, Entity, crate::game::systems::actions::Swing, Fixed),
    pub on_damage_shadow_shaman: fn(&mut World, &[Landed]),
    pub shackles_begins: fn(&mut World, CastCx) -> CastResult,
    pub shackles_during: fn(&mut World, Entity, Target) -> bool,
    pub shackles_ends: fn(&mut World, Entity, Target),
    pub teardown_shadow_shaman: fn(&mut World, Entity, bool),
    pub tick_shadow_shaman: fn(&mut World),
    pub trigger_fowl_play: fn(&mut World, Entity),
}

impl World {
    #[inline]
    pub fn cast_ether_shock(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shadow_shaman.cast_ether_shock)(self, a0)
    }
    #[inline]
    pub fn cast_mass_serpent_ward(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shadow_shaman.cast_mass_serpent_ward)(self, a0)
    }
    #[inline]
    pub fn cast_shadow_shaman_voodoo(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shadow_shaman.cast_shadow_shaman_voodoo)(self, a0)
    }
    #[inline]
    pub fn cast_urnaconda(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shadow_shaman.cast_urnaconda)(self, a0)
    }
    #[inline]
    pub fn fire_serpent_ward_split_shots(
        &mut self,
        a0: Entity,
        a1: Entity,
        a2: crate::game::systems::actions::Swing,
        a3: Fixed,
    ) {
        (self.kits.shadow_shaman.fire_serpent_ward_split_shots)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn on_damage_shadow_shaman(&mut self, a0: &[Landed]) {
        (self.kits.shadow_shaman.on_damage_shadow_shaman)(self, a0)
    }
    #[inline]
    pub fn shackles_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shadow_shaman.shackles_begins)(self, a0)
    }
    #[inline]
    pub fn shackles_during(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.shadow_shaman.shackles_during)(self, a0, a1)
    }
    #[inline]
    pub fn shackles_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.shadow_shaman.shackles_ends)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_shadow_shaman(&mut self, a0: Entity, a1: bool) {
        (self.kits.shadow_shaman.teardown_shadow_shaman)(self, a0, a1)
    }
    #[inline]
    pub fn tick_shadow_shaman(&mut self) {
        (self.kits.shadow_shaman.tick_shadow_shaman)(self)
    }
    #[inline]
    pub fn trigger_fowl_play(&mut self, a0: Entity) {
        (self.kits.shadow_shaman.trigger_fowl_play)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_ether_shock: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shadow_shaman::cast_ether_shock` invoked with stub KitCalls")
    },
    cast_mass_serpent_ward: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shadow_shaman::cast_mass_serpent_ward` invoked with stub KitCalls")
    },
    cast_shadow_shaman_voodoo: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shadow_shaman::cast_shadow_shaman_voodoo` invoked with stub KitCalls")
    },
    cast_urnaconda: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shadow_shaman::cast_urnaconda` invoked with stub KitCalls")
    },
    fire_serpent_ward_split_shots: |_: &mut World,
                                    _: Entity,
                                    _: Entity,
                                    _: crate::game::systems::actions::Swing,
                                    _: Fixed| {
        panic!("kit call `shadow_shaman::fire_serpent_ward_split_shots` invoked with stub KitCalls")
    },
    on_damage_shadow_shaman: |_: &mut World, _: &[Landed]| {
        panic!("kit call `shadow_shaman::on_damage_shadow_shaman` invoked with stub KitCalls")
    },
    shackles_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shadow_shaman::shackles_begins` invoked with stub KitCalls")
    },
    shackles_during: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `shadow_shaman::shackles_during` invoked with stub KitCalls")
    },
    shackles_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `shadow_shaman::shackles_ends` invoked with stub KitCalls")
    },
    teardown_shadow_shaman: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `shadow_shaman::teardown_shadow_shaman` invoked with stub KitCalls")
    },
    tick_shadow_shaman: |_: &mut World| {
        panic!("kit call `shadow_shaman::tick_shadow_shaman` invoked with stub KitCalls")
    },
    trigger_fowl_play: |_: &mut World, _: Entity| {
        panic!("kit call `shadow_shaman::trigger_fowl_play` invoked with stub KitCalls")
    },
};
