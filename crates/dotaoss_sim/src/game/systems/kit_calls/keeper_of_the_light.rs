//! Generated `KitCalls` table and forwarders for `keeper_of_the_light`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_blinding_light: fn(&mut World, CastCx) -> CastResult,
    pub cast_chakra_magic: fn(&mut World, CastCx) -> CastResult,
    pub cast_illuminate: fn(&mut World, CastCx) -> CastResult,
    pub cast_illuminate_end: fn(&mut World, CastCx) -> CastResult,
    pub cast_solar_bind: fn(&mut World, CastCx) -> CastResult,
    pub cast_spirit_form: fn(&mut World, CastCx) -> CastResult,
    pub cast_will_o_wisp: fn(&mut World, CastCx) -> CastResult,
    pub cleanup_kotl_entity: fn(&mut World, Entity, bool),
    pub illuminate_during: fn(&mut World, Entity, Target) -> bool,
    pub illuminate_release_channel: fn(&mut World, Entity, Target),
    pub on_unit_death_kotl: fn(&mut World, Entity),
    pub reflect_solar_bind: fn(&mut World, Entity, Entity, u8),
    pub tick_kotl: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_blinding_light(&mut self, a0: CastCx) -> CastResult {
        (self.kits.keeper_of_the_light.cast_blinding_light)(self, a0)
    }
    #[inline]
    pub fn cast_chakra_magic(&mut self, a0: CastCx) -> CastResult {
        (self.kits.keeper_of_the_light.cast_chakra_magic)(self, a0)
    }
    #[inline]
    pub fn cast_illuminate(&mut self, a0: CastCx) -> CastResult {
        (self.kits.keeper_of_the_light.cast_illuminate)(self, a0)
    }
    #[inline]
    pub fn cast_illuminate_end(&mut self, a0: CastCx) -> CastResult {
        (self.kits.keeper_of_the_light.cast_illuminate_end)(self, a0)
    }
    #[inline]
    pub fn cast_solar_bind(&mut self, a0: CastCx) -> CastResult {
        (self.kits.keeper_of_the_light.cast_solar_bind)(self, a0)
    }
    #[inline]
    pub fn cast_spirit_form(&mut self, a0: CastCx) -> CastResult {
        (self.kits.keeper_of_the_light.cast_spirit_form)(self, a0)
    }
    #[inline]
    pub fn cast_will_o_wisp(&mut self, a0: CastCx) -> CastResult {
        (self.kits.keeper_of_the_light.cast_will_o_wisp)(self, a0)
    }
    #[inline]
    pub fn cleanup_kotl_entity(&mut self, a0: Entity, a1: bool) {
        (self.kits.keeper_of_the_light.cleanup_kotl_entity)(self, a0, a1)
    }
    #[inline]
    pub fn illuminate_during(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.keeper_of_the_light.illuminate_during)(self, a0, a1)
    }
    #[inline]
    pub fn illuminate_release_channel(&mut self, a0: Entity, a1: Target) {
        (self.kits.keeper_of_the_light.illuminate_release_channel)(self, a0, a1)
    }
    #[inline]
    pub fn on_unit_death_kotl(&mut self, a0: Entity) {
        (self.kits.keeper_of_the_light.on_unit_death_kotl)(self, a0)
    }
    #[inline]
    pub fn reflect_solar_bind(&mut self, a0: Entity, a1: Entity, a2: u8) {
        (self.kits.keeper_of_the_light.reflect_solar_bind)(self, a0, a1, a2)
    }
    #[inline]
    pub fn tick_kotl(&mut self) {
        (self.kits.keeper_of_the_light.tick_kotl)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_blinding_light: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `keeper_of_the_light::cast_blinding_light` invoked with stub KitCalls")
    },
    cast_chakra_magic: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `keeper_of_the_light::cast_chakra_magic` invoked with stub KitCalls")
    },
    cast_illuminate: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `keeper_of_the_light::cast_illuminate` invoked with stub KitCalls")
    },
    cast_illuminate_end: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `keeper_of_the_light::cast_illuminate_end` invoked with stub KitCalls")
    },
    cast_solar_bind: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `keeper_of_the_light::cast_solar_bind` invoked with stub KitCalls")
    },
    cast_spirit_form: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `keeper_of_the_light::cast_spirit_form` invoked with stub KitCalls")
    },
    cast_will_o_wisp: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `keeper_of_the_light::cast_will_o_wisp` invoked with stub KitCalls")
    },
    cleanup_kotl_entity: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `keeper_of_the_light::cleanup_kotl_entity` invoked with stub KitCalls")
    },
    illuminate_during: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `keeper_of_the_light::illuminate_during` invoked with stub KitCalls")
    },
    illuminate_release_channel: |_: &mut World, _: Entity, _: Target| {
        panic!(
            "kit call `keeper_of_the_light::illuminate_release_channel` invoked with stub KitCalls"
        )
    },
    on_unit_death_kotl: |_: &mut World, _: Entity| {
        panic!("kit call `keeper_of_the_light::on_unit_death_kotl` invoked with stub KitCalls")
    },
    reflect_solar_bind: |_: &mut World, _: Entity, _: Entity, _: u8| {
        panic!("kit call `keeper_of_the_light::reflect_solar_bind` invoked with stub KitCalls")
    },
    tick_kotl: |_: &mut World| {
        panic!("kit call `keeper_of_the_light::tick_kotl` invoked with stub KitCalls")
    },
};
