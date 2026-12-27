//! Generated `KitCalls` table and forwarders for `visage`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub break_silent_as_the_grave: fn(&mut World, Entity) -> bool,
    pub cast_cloak_stone_form: fn(&mut World, CastCx) -> CastResult,
    pub cast_familiar_recall: fn(&mut World, CastCx) -> CastResult,
    pub cast_grave_chill: fn(&mut World, CastCx) -> CastResult,
    pub cast_silent_as_the_grave: fn(&mut World, CastCx) -> CastResult,
    pub cast_soul_assumption: fn(&mut World, CastCx) -> CastResult,
    pub cast_stone_form_self_cast: fn(&mut World, CastCx) -> CastResult,
    pub cast_summon_familiars_stone_form: fn(&mut World, CastCx) -> CastResult,
    pub cast_summon_or_recall_familiars: fn(&mut World, CastCx) -> CastResult,
    pub land_after_silent_as_the_grave: fn(&mut World, Entity),
    pub on_attack_landed_visage: fn(&mut World, Entity, Entity, i32),
    pub on_damage_visage: fn(&mut World, &[Landed]),
    pub teardown_visage: fn(&mut World, Entity, bool),
    pub tick_visage: fn(&mut World),
}

impl World {
    #[inline]
    pub fn break_silent_as_the_grave(&mut self, a0: Entity) -> bool {
        (self.kits.visage.break_silent_as_the_grave)(self, a0)
    }
    #[inline]
    pub fn cast_cloak_stone_form(&mut self, a0: CastCx) -> CastResult {
        (self.kits.visage.cast_cloak_stone_form)(self, a0)
    }
    #[inline]
    pub fn cast_familiar_recall(&mut self, a0: CastCx) -> CastResult {
        (self.kits.visage.cast_familiar_recall)(self, a0)
    }
    #[inline]
    pub fn cast_grave_chill(&mut self, a0: CastCx) -> CastResult {
        (self.kits.visage.cast_grave_chill)(self, a0)
    }
    #[inline]
    pub fn cast_silent_as_the_grave(&mut self, a0: CastCx) -> CastResult {
        (self.kits.visage.cast_silent_as_the_grave)(self, a0)
    }
    #[inline]
    pub fn cast_soul_assumption(&mut self, a0: CastCx) -> CastResult {
        (self.kits.visage.cast_soul_assumption)(self, a0)
    }
    #[inline]
    pub fn cast_stone_form_self_cast(&mut self, a0: CastCx) -> CastResult {
        (self.kits.visage.cast_stone_form_self_cast)(self, a0)
    }
    #[inline]
    pub fn cast_summon_familiars_stone_form(&mut self, a0: CastCx) -> CastResult {
        (self.kits.visage.cast_summon_familiars_stone_form)(self, a0)
    }
    #[inline]
    pub fn cast_summon_or_recall_familiars(&mut self, a0: CastCx) -> CastResult {
        (self.kits.visage.cast_summon_or_recall_familiars)(self, a0)
    }
    #[inline]
    pub fn land_after_silent_as_the_grave(&mut self, a0: Entity) {
        (self.kits.visage.land_after_silent_as_the_grave)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_visage(&mut self, a0: Entity, a1: Entity, a2: i32) {
        (self.kits.visage.on_attack_landed_visage)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_damage_visage(&mut self, a0: &[Landed]) {
        (self.kits.visage.on_damage_visage)(self, a0)
    }
    #[inline]
    pub fn teardown_visage(&mut self, a0: Entity, a1: bool) {
        (self.kits.visage.teardown_visage)(self, a0, a1)
    }
    #[inline]
    pub fn tick_visage(&mut self) {
        (self.kits.visage.tick_visage)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    break_silent_as_the_grave: |_: &mut World, _: Entity| -> bool {
        panic!("kit call `visage::break_silent_as_the_grave` invoked with stub KitCalls")
    },
    cast_cloak_stone_form: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `visage::cast_cloak_stone_form` invoked with stub KitCalls")
    },
    cast_familiar_recall: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `visage::cast_familiar_recall` invoked with stub KitCalls")
    },
    cast_grave_chill: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `visage::cast_grave_chill` invoked with stub KitCalls")
    },
    cast_silent_as_the_grave: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `visage::cast_silent_as_the_grave` invoked with stub KitCalls")
    },
    cast_soul_assumption: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `visage::cast_soul_assumption` invoked with stub KitCalls")
    },
    cast_stone_form_self_cast: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `visage::cast_stone_form_self_cast` invoked with stub KitCalls")
    },
    cast_summon_familiars_stone_form: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `visage::cast_summon_familiars_stone_form` invoked with stub KitCalls")
    },
    cast_summon_or_recall_familiars: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `visage::cast_summon_or_recall_familiars` invoked with stub KitCalls")
    },
    land_after_silent_as_the_grave: |_: &mut World, _: Entity| {
        panic!("kit call `visage::land_after_silent_as_the_grave` invoked with stub KitCalls")
    },
    on_attack_landed_visage: |_: &mut World, _: Entity, _: Entity, _: i32| {
        panic!("kit call `visage::on_attack_landed_visage` invoked with stub KitCalls")
    },
    on_damage_visage: |_: &mut World, _: &[Landed]| {
        panic!("kit call `visage::on_damage_visage` invoked with stub KitCalls")
    },
    teardown_visage: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `visage::teardown_visage` invoked with stub KitCalls")
    },
    tick_visage: |_: &mut World| {
        panic!("kit call `visage::tick_visage` invoked with stub KitCalls")
    },
};
