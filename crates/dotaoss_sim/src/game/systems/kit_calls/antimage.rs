//! Generated `KitCalls` table and forwarders for `antimage`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_antimage_blink: fn(&mut World, CastCx) -> CastResult,
    pub cast_counterspell: fn(&mut World, CastCx) -> CastResult,
    pub cast_mana_void: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_antimage: fn(&mut World, Entity, Entity),
    pub on_counterspell_reflect: fn(&mut World, Entity, Entity),
}

impl World {
    #[inline]
    pub fn cast_antimage_blink(&mut self, a0: CastCx) -> CastResult {
        (self.kits.antimage.cast_antimage_blink)(self, a0)
    }
    #[inline]
    pub fn cast_counterspell(&mut self, a0: CastCx) -> CastResult {
        (self.kits.antimage.cast_counterspell)(self, a0)
    }
    #[inline]
    pub fn cast_mana_void(&mut self, a0: CastCx) -> CastResult {
        (self.kits.antimage.cast_mana_void)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_antimage(&mut self, a0: Entity, a1: Entity) {
        (self.kits.antimage.on_attack_landed_antimage)(self, a0, a1)
    }
    #[inline]
    pub fn on_counterspell_reflect(&mut self, a0: Entity, a1: Entity) {
        (self.kits.antimage.on_counterspell_reflect)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_antimage_blink: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `antimage::cast_antimage_blink` invoked with stub KitCalls")
    },
    cast_counterspell: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `antimage::cast_counterspell` invoked with stub KitCalls")
    },
    cast_mana_void: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `antimage::cast_mana_void` invoked with stub KitCalls")
    },
    on_attack_landed_antimage: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `antimage::on_attack_landed_antimage` invoked with stub KitCalls")
    },
    on_counterspell_reflect: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `antimage::on_counterspell_reflect` invoked with stub KitCalls")
    },
};
