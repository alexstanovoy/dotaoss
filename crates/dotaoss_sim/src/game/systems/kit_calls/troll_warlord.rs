//! Generated `KitCalls` table and forwarders for `troll_warlord`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_battle_trance: fn(&mut World, CastCx) -> CastResult,
    pub cast_switch_stance: fn(&mut World, CastCx) -> CastResult,
    pub cast_whirling_axes_melee: fn(&mut World, CastCx) -> CastResult,
    pub cast_whirling_axes_ranged: fn(&mut World, CastCx) -> CastResult,
    pub cleanup_troll_warlord: fn(&mut World, Entity, bool),
    pub on_attack_landed_troll_warlord: fn(&mut World, Entity, Entity),
    pub tick_troll_warlord: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_battle_trance(&mut self, a0: CastCx) -> CastResult {
        (self.kits.troll_warlord.cast_battle_trance)(self, a0)
    }
    #[inline]
    pub fn cast_switch_stance(&mut self, a0: CastCx) -> CastResult {
        (self.kits.troll_warlord.cast_switch_stance)(self, a0)
    }
    #[inline]
    pub fn cast_whirling_axes_melee(&mut self, a0: CastCx) -> CastResult {
        (self.kits.troll_warlord.cast_whirling_axes_melee)(self, a0)
    }
    #[inline]
    pub fn cast_whirling_axes_ranged(&mut self, a0: CastCx) -> CastResult {
        (self.kits.troll_warlord.cast_whirling_axes_ranged)(self, a0)
    }
    #[inline]
    pub fn cleanup_troll_warlord(&mut self, a0: Entity, a1: bool) {
        (self.kits.troll_warlord.cleanup_troll_warlord)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_troll_warlord(&mut self, a0: Entity, a1: Entity) {
        (self.kits.troll_warlord.on_attack_landed_troll_warlord)(self, a0, a1)
    }
    #[inline]
    pub fn tick_troll_warlord(&mut self) {
        (self.kits.troll_warlord.tick_troll_warlord)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_battle_trance: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `troll_warlord::cast_battle_trance` invoked with stub KitCalls")
    },
    cast_switch_stance: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `troll_warlord::cast_switch_stance` invoked with stub KitCalls")
    },
    cast_whirling_axes_melee: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `troll_warlord::cast_whirling_axes_melee` invoked with stub KitCalls")
    },
    cast_whirling_axes_ranged: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `troll_warlord::cast_whirling_axes_ranged` invoked with stub KitCalls")
    },
    cleanup_troll_warlord: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `troll_warlord::cleanup_troll_warlord` invoked with stub KitCalls")
    },
    on_attack_landed_troll_warlord: |_: &mut World, _: Entity, _: Entity| {
        panic!(
            "kit call `troll_warlord::on_attack_landed_troll_warlord` invoked with stub KitCalls"
        )
    },
    tick_troll_warlord: |_: &mut World| {
        panic!("kit call `troll_warlord::tick_troll_warlord` invoked with stub KitCalls")
    },
};
