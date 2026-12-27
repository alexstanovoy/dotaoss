//! Generated `KitCalls` table and forwarders for `lycan`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Modifier, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub break_lycan_wolf_invisibility: fn(&mut World, Entity),
    pub cast_howl: fn(&mut World, CastCx) -> CastResult,
    pub cast_shapeshift: fn(&mut World, CastCx) -> CastResult,
    pub cast_summon_wolves: fn(&mut World, CastCx) -> CastResult,
    pub cast_wolf_bite: fn(&mut World, CastCx) -> CastResult,
    pub cast_wolf_hightail: fn(&mut World, CastCx) -> CastResult,
    pub clear_lycan_state: fn(&mut World, Entity, bool),
    pub lycan_modifier_expired: fn(&mut World, Entity, &Modifier),
    pub on_attack_landed_lycan: fn(&mut World, Entity, Entity, &crate::game::Landed),
    pub tick_lycan: fn(&mut World),
}

impl World {
    #[inline]
    pub fn break_lycan_wolf_invisibility(&mut self, a0: Entity) {
        (self.kits.lycan.break_lycan_wolf_invisibility)(self, a0)
    }
    #[inline]
    pub fn cast_howl(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lycan.cast_howl)(self, a0)
    }
    #[inline]
    pub fn cast_shapeshift(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lycan.cast_shapeshift)(self, a0)
    }
    #[inline]
    pub fn cast_summon_wolves(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lycan.cast_summon_wolves)(self, a0)
    }
    #[inline]
    pub fn cast_wolf_bite(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lycan.cast_wolf_bite)(self, a0)
    }
    #[inline]
    pub fn cast_wolf_hightail(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lycan.cast_wolf_hightail)(self, a0)
    }
    #[inline]
    pub fn clear_lycan_state(&mut self, a0: Entity, a1: bool) {
        (self.kits.lycan.clear_lycan_state)(self, a0, a1)
    }
    #[inline]
    pub fn lycan_modifier_expired(&mut self, a0: Entity, a1: &Modifier) {
        (self.kits.lycan.lycan_modifier_expired)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_lycan(&mut self, a0: Entity, a1: Entity, a2: &crate::game::Landed) {
        (self.kits.lycan.on_attack_landed_lycan)(self, a0, a1, a2)
    }
    #[inline]
    pub fn tick_lycan(&mut self) {
        (self.kits.lycan.tick_lycan)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    break_lycan_wolf_invisibility: |_: &mut World, _: Entity| {
        panic!("kit call `lycan::break_lycan_wolf_invisibility` invoked with stub KitCalls")
    },
    cast_howl: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lycan::cast_howl` invoked with stub KitCalls")
    },
    cast_shapeshift: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lycan::cast_shapeshift` invoked with stub KitCalls")
    },
    cast_summon_wolves: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lycan::cast_summon_wolves` invoked with stub KitCalls")
    },
    cast_wolf_bite: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lycan::cast_wolf_bite` invoked with stub KitCalls")
    },
    cast_wolf_hightail: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lycan::cast_wolf_hightail` invoked with stub KitCalls")
    },
    clear_lycan_state: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `lycan::clear_lycan_state` invoked with stub KitCalls")
    },
    lycan_modifier_expired: |_: &mut World, _: Entity, _: &Modifier| {
        panic!("kit call `lycan::lycan_modifier_expired` invoked with stub KitCalls")
    },
    on_attack_landed_lycan: |_: &mut World, _: Entity, _: Entity, _: &crate::game::Landed| {
        panic!("kit call `lycan::on_attack_landed_lycan` invoked with stub KitCalls")
    },
    tick_lycan: |_: &mut World| panic!("kit call `lycan::tick_lycan` invoked with stub KitCalls"),
};
