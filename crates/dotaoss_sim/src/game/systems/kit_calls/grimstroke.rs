//! Generated `KitCalls` table and forwarders for `grimstroke`.

use crate::game::systems::grimstroke::SoulbindPair;
use crate::game::{CastCx, CastResult, Entity, Landed, World};
use dotaoss_proto::{AbilityId as Ab, Target};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_dark_portrait: fn(&mut World, CastCx) -> CastResult,
    pub cast_ink_swell: fn(&mut World, CastCx) -> CastResult,
    pub cast_phantoms_embrace: fn(&mut World, CastCx) -> CastResult,
    pub cast_soulbind: fn(&mut World, CastCx) -> CastResult,
    pub cast_stroke_of_fate: fn(&mut World, CastCx) -> CastResult,
    pub maybe_duplicate_soulbind_ability: fn(&mut World, Entity, Ab, u8, Target),
    pub on_damage_grimstroke: fn(&mut World, &Landed),
    pub soulbind_copy_target: fn(&World, Entity, Target) -> Option<(Target, u8)>,
    pub soulbind_of: fn(&World, Entity) -> Option<(SoulbindPair, Entity)>,
    pub teardown_grimstroke: fn(&mut World, Entity, bool),
    pub tick_grimstroke: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_dark_portrait(&mut self, a0: CastCx) -> CastResult {
        (self.kits.grimstroke.cast_dark_portrait)(self, a0)
    }
    #[inline]
    pub fn cast_ink_swell(&mut self, a0: CastCx) -> CastResult {
        (self.kits.grimstroke.cast_ink_swell)(self, a0)
    }
    #[inline]
    pub fn cast_phantoms_embrace(&mut self, a0: CastCx) -> CastResult {
        (self.kits.grimstroke.cast_phantoms_embrace)(self, a0)
    }
    #[inline]
    pub fn cast_soulbind(&mut self, a0: CastCx) -> CastResult {
        (self.kits.grimstroke.cast_soulbind)(self, a0)
    }
    #[inline]
    pub fn cast_stroke_of_fate(&mut self, a0: CastCx) -> CastResult {
        (self.kits.grimstroke.cast_stroke_of_fate)(self, a0)
    }
    #[inline]
    pub fn maybe_duplicate_soulbind_ability(&mut self, a0: Entity, a1: Ab, a2: u8, a3: Target) {
        (self.kits.grimstroke.maybe_duplicate_soulbind_ability)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn on_damage_grimstroke(&mut self, a0: &Landed) {
        (self.kits.grimstroke.on_damage_grimstroke)(self, a0)
    }
    #[inline]
    pub fn soulbind_copy_target(&self, a0: Entity, a1: Target) -> Option<(Target, u8)> {
        (self.kits.grimstroke.soulbind_copy_target)(self, a0, a1)
    }
    #[inline]
    pub fn soulbind_of(&self, a0: Entity) -> Option<(SoulbindPair, Entity)> {
        (self.kits.grimstroke.soulbind_of)(self, a0)
    }
    #[inline]
    pub fn teardown_grimstroke(&mut self, a0: Entity, a1: bool) {
        (self.kits.grimstroke.teardown_grimstroke)(self, a0, a1)
    }
    #[inline]
    pub fn tick_grimstroke(&mut self) {
        (self.kits.grimstroke.tick_grimstroke)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_dark_portrait: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `grimstroke::cast_dark_portrait` invoked with stub KitCalls")
    },
    cast_ink_swell: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `grimstroke::cast_ink_swell` invoked with stub KitCalls")
    },
    cast_phantoms_embrace: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `grimstroke::cast_phantoms_embrace` invoked with stub KitCalls")
    },
    cast_soulbind: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `grimstroke::cast_soulbind` invoked with stub KitCalls")
    },
    cast_stroke_of_fate: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `grimstroke::cast_stroke_of_fate` invoked with stub KitCalls")
    },
    maybe_duplicate_soulbind_ability: |_: &mut World, _: Entity, _: Ab, _: u8, _: Target| {
        panic!("kit call `grimstroke::maybe_duplicate_soulbind_ability` invoked with stub KitCalls")
    },
    on_damage_grimstroke: |_: &mut World, _: &Landed| {
        panic!("kit call `grimstroke::on_damage_grimstroke` invoked with stub KitCalls")
    },
    soulbind_copy_target: |_: &World, _: Entity, _: Target| -> Option<(Target, u8)> {
        panic!("kit call `grimstroke::soulbind_copy_target` invoked with stub KitCalls")
    },
    soulbind_of: |_: &World, _: Entity| -> Option<(SoulbindPair, Entity)> {
        panic!("kit call `grimstroke::soulbind_of` invoked with stub KitCalls")
    },
    teardown_grimstroke: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `grimstroke::teardown_grimstroke` invoked with stub KitCalls")
    },
    tick_grimstroke: |_: &mut World| {
        panic!("kit call `grimstroke::tick_grimstroke` invoked with stub KitCalls")
    },
};
