//! Generated `KitCalls` table and forwarders for `drow_ranger`.

use crate::engine::Entity;
use crate::game::systems::strike::Boost;
use crate::game::{CastCx, CastResult, GroundWave, GustImpact, HitEffect, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub apply_frost_arrows_debuffs: fn(&mut World, Entity, Entity, usize, bool),
    pub apply_marksmanship: fn(&mut World, Entity, Entity, &mut Boost),
    pub cast_frost_arrows: fn(&mut World, CastCx) -> CastResult,
    pub cast_glacier: fn(&mut World, CastCx) -> CastResult,
    pub cast_gust: fn(&mut World, CastCx) -> CastResult,
    pub enforce_drow_glaciers: fn(&mut World),
    pub hit_with_gust: fn(&mut World, Entity, &GroundWave, GustImpact),
    pub maybe_consume_frost_arrows: fn(&mut World, Entity, Entity) -> HitEffect,
    pub multishot_begins: fn(&mut World, CastCx) -> CastResult,
    pub multishot_during: fn(&mut World, Entity, Target) -> bool,
    pub multishot_ends: fn(&mut World, Entity, Target),
    pub on_attack_landed_drow_ranger: fn(&mut World, Entity, Entity, HitEffect),
    pub on_unit_death_drow_ranger: fn(&mut World, Entity),
    pub teardown_drow_ranger: fn(&mut World, Entity, bool),
    pub tick_drow_ranger: fn(&mut World),
}

impl World {
    #[inline]
    pub fn apply_frost_arrows_debuffs(&mut self, a0: Entity, a1: Entity, a2: usize, a3: bool) {
        (self.kits.drow_ranger.apply_frost_arrows_debuffs)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn apply_marksmanship(&mut self, a0: Entity, a1: Entity, a2: &mut Boost) {
        (self.kits.drow_ranger.apply_marksmanship)(self, a0, a1, a2)
    }
    #[inline]
    pub fn cast_frost_arrows(&mut self, a0: CastCx) -> CastResult {
        (self.kits.drow_ranger.cast_frost_arrows)(self, a0)
    }
    #[inline]
    pub fn cast_glacier(&mut self, a0: CastCx) -> CastResult {
        (self.kits.drow_ranger.cast_glacier)(self, a0)
    }
    #[inline]
    pub fn cast_gust(&mut self, a0: CastCx) -> CastResult {
        (self.kits.drow_ranger.cast_gust)(self, a0)
    }
    #[inline]
    pub fn enforce_drow_glaciers(&mut self) {
        (self.kits.drow_ranger.enforce_drow_glaciers)(self)
    }
    #[inline]
    pub fn hit_with_gust(&mut self, a0: Entity, a1: &GroundWave, a2: GustImpact) {
        (self.kits.drow_ranger.hit_with_gust)(self, a0, a1, a2)
    }
    #[inline]
    pub fn maybe_consume_frost_arrows(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.drow_ranger.maybe_consume_frost_arrows)(self, a0, a1)
    }
    #[inline]
    pub fn multishot_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.drow_ranger.multishot_begins)(self, a0)
    }
    #[inline]
    pub fn multishot_during(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.drow_ranger.multishot_during)(self, a0, a1)
    }
    #[inline]
    pub fn multishot_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.drow_ranger.multishot_ends)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_drow_ranger(&mut self, a0: Entity, a1: Entity, a2: HitEffect) {
        (self.kits.drow_ranger.on_attack_landed_drow_ranger)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_unit_death_drow_ranger(&mut self, a0: Entity) {
        (self.kits.drow_ranger.on_unit_death_drow_ranger)(self, a0)
    }
    #[inline]
    pub fn teardown_drow_ranger(&mut self, a0: Entity, a1: bool) {
        (self.kits.drow_ranger.teardown_drow_ranger)(self, a0, a1)
    }
    #[inline]
    pub fn tick_drow_ranger(&mut self) {
        (self.kits.drow_ranger.tick_drow_ranger)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    apply_frost_arrows_debuffs: |_: &mut World, _: Entity, _: Entity, _: usize, _: bool| {
        panic!("kit call `drow_ranger::apply_frost_arrows_debuffs` invoked with stub KitCalls")
    },
    apply_marksmanship: |_: &mut World, _: Entity, _: Entity, _: &mut Boost| {
        panic!("kit call `drow_ranger::apply_marksmanship` invoked with stub KitCalls")
    },
    cast_frost_arrows: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `drow_ranger::cast_frost_arrows` invoked with stub KitCalls")
    },
    cast_glacier: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `drow_ranger::cast_glacier` invoked with stub KitCalls")
    },
    cast_gust: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `drow_ranger::cast_gust` invoked with stub KitCalls")
    },
    enforce_drow_glaciers: |_: &mut World| {
        panic!("kit call `drow_ranger::enforce_drow_glaciers` invoked with stub KitCalls")
    },
    hit_with_gust: |_: &mut World, _: Entity, _: &GroundWave, _: GustImpact| {
        panic!("kit call `drow_ranger::hit_with_gust` invoked with stub KitCalls")
    },
    maybe_consume_frost_arrows: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!("kit call `drow_ranger::maybe_consume_frost_arrows` invoked with stub KitCalls")
    },
    multishot_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `drow_ranger::multishot_begins` invoked with stub KitCalls")
    },
    multishot_during: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `drow_ranger::multishot_during` invoked with stub KitCalls")
    },
    multishot_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `drow_ranger::multishot_ends` invoked with stub KitCalls")
    },
    on_attack_landed_drow_ranger: |_: &mut World, _: Entity, _: Entity, _: HitEffect| {
        panic!("kit call `drow_ranger::on_attack_landed_drow_ranger` invoked with stub KitCalls")
    },
    on_unit_death_drow_ranger: |_: &mut World, _: Entity| {
        panic!("kit call `drow_ranger::on_unit_death_drow_ranger` invoked with stub KitCalls")
    },
    teardown_drow_ranger: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `drow_ranger::teardown_drow_ranger` invoked with stub KitCalls")
    },
    tick_drow_ranger: |_: &mut World| {
        panic!("kit call `drow_ranger::tick_drow_ranger` invoked with stub KitCalls")
    },
};
