//! Generated `KitCalls` table and forwarders for `terrorblade`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Modifier, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_conjure_image: fn(&mut World, CastCx) -> CastResult,
    pub cast_demon_zeal: fn(&mut World, CastCx) -> CastResult,
    pub cast_metamorphosis: fn(&mut World, CastCx) -> CastResult,
    pub cast_reflection: fn(&mut World, CastCx) -> CastResult,
    pub cast_sunder: fn(&mut World, CastCx) -> CastResult,
    pub cast_sunder_with_minimum: fn(&mut World, Entity, Target, i32) -> bool,
    pub cast_terror_wave: fn(&mut World, CastCx) -> CastResult,
    pub metamorphosis_on: fn(&World, Entity) -> Option<&Modifier>,
    pub reflection_suppressed: fn(&World, Entity) -> bool,
    pub teardown_terrorblade: fn(&mut World, Entity, bool),
    pub tick_terrorblade: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_conjure_image(&mut self, a0: CastCx) -> CastResult {
        (self.kits.terrorblade.cast_conjure_image)(self, a0)
    }
    #[inline]
    pub fn cast_demon_zeal(&mut self, a0: CastCx) -> CastResult {
        (self.kits.terrorblade.cast_demon_zeal)(self, a0)
    }
    #[inline]
    pub fn cast_metamorphosis(&mut self, a0: CastCx) -> CastResult {
        (self.kits.terrorblade.cast_metamorphosis)(self, a0)
    }
    #[inline]
    pub fn cast_reflection(&mut self, a0: CastCx) -> CastResult {
        (self.kits.terrorblade.cast_reflection)(self, a0)
    }
    #[inline]
    pub fn cast_sunder(&mut self, a0: CastCx) -> CastResult {
        (self.kits.terrorblade.cast_sunder)(self, a0)
    }
    #[inline]
    pub fn cast_sunder_with_minimum(&mut self, a0: Entity, a1: Target, a2: i32) -> bool {
        (self.kits.terrorblade.cast_sunder_with_minimum)(self, a0, a1, a2)
    }
    #[inline]
    pub fn cast_terror_wave(&mut self, a0: CastCx) -> CastResult {
        (self.kits.terrorblade.cast_terror_wave)(self, a0)
    }
    #[inline]
    pub fn metamorphosis_on(&self, a0: Entity) -> Option<&Modifier> {
        (self.kits.terrorblade.metamorphosis_on)(self, a0)
    }
    #[inline]
    pub fn reflection_suppressed(&self, a0: Entity) -> bool {
        (self.kits.terrorblade.reflection_suppressed)(self, a0)
    }
    #[inline]
    pub fn teardown_terrorblade(&mut self, a0: Entity, a1: bool) {
        (self.kits.terrorblade.teardown_terrorblade)(self, a0, a1)
    }
    #[inline]
    pub fn tick_terrorblade(&mut self) {
        (self.kits.terrorblade.tick_terrorblade)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_conjure_image: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `terrorblade::cast_conjure_image` invoked with stub KitCalls")
    },
    cast_demon_zeal: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `terrorblade::cast_demon_zeal` invoked with stub KitCalls")
    },
    cast_metamorphosis: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `terrorblade::cast_metamorphosis` invoked with stub KitCalls")
    },
    cast_reflection: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `terrorblade::cast_reflection` invoked with stub KitCalls")
    },
    cast_sunder: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `terrorblade::cast_sunder` invoked with stub KitCalls")
    },
    cast_sunder_with_minimum: |_: &mut World, _: Entity, _: Target, _: i32| -> bool {
        panic!("kit call `terrorblade::cast_sunder_with_minimum` invoked with stub KitCalls")
    },
    cast_terror_wave: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `terrorblade::cast_terror_wave` invoked with stub KitCalls")
    },
    metamorphosis_on: |_: &World, _: Entity| -> Option<&Modifier> {
        panic!("kit call `terrorblade::metamorphosis_on` invoked with stub KitCalls")
    },
    reflection_suppressed: |_: &World, _: Entity| -> bool {
        panic!("kit call `terrorblade::reflection_suppressed` invoked with stub KitCalls")
    },
    teardown_terrorblade: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `terrorblade::teardown_terrorblade` invoked with stub KitCalls")
    },
    tick_terrorblade: |_: &mut World| {
        panic!("kit call `terrorblade::tick_terrorblade` invoked with stub KitCalls")
    },
};
