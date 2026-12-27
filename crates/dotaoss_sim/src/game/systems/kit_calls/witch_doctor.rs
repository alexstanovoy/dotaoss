//! Generated `KitCalls` table and forwarders for `witch_doctor`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Modifier, TrackingProjectile, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_maledict: fn(&mut World, CastCx) -> CastResult,
    pub cast_paralyzing_cask: fn(&mut World, CastCx) -> CastResult,
    pub cast_voodoo_switcheroo: fn(&mut World, CastCx) -> CastResult,
    pub clear_death_wards: fn(&mut World, Entity, bool),
    pub consume_grisgris: fn(&mut World, Entity) -> bool,
    pub death_ward_begins: fn(&mut World, CastCx) -> CastResult,
    pub death_ward_ends: fn(&mut World, Entity, Target),
    pub death_ward_holds: fn(&mut World, Entity, Target) -> bool,
    pub death_ward_shot_impact: fn(&mut World, Entity, TrackingProjectile),
    pub maledict_spread_impact: fn(&mut World, Entity, TrackingProjectile),
    pub on_death_grisgris: fn(&mut World, Entity, i32),
    pub paralyzing_cask_impact: fn(&mut World, Entity, TrackingProjectile),
    pub sync_shard_abilities: fn(&mut World),
    pub tick_maledict: fn(&mut World, Entity, Modifier),
    pub tick_voodoo_restoration: fn(&mut World, Entity, u8, u32),
    pub tick_voodoo_restoration_heal: fn(&mut World, Entity, Option<Entity>, i32, u8, u32),
    pub tick_witch_doctor: fn(&mut World),
    pub toggle_voodoo_restoration: fn(&mut World, CastCx) -> CastResult,
    pub voodoo_restoration_off: fn(&mut World, Entity),
}

impl World {
    #[inline]
    pub fn cast_maledict(&mut self, a0: CastCx) -> CastResult {
        (self.kits.witch_doctor.cast_maledict)(self, a0)
    }
    #[inline]
    pub fn cast_paralyzing_cask(&mut self, a0: CastCx) -> CastResult {
        (self.kits.witch_doctor.cast_paralyzing_cask)(self, a0)
    }
    #[inline]
    pub fn cast_voodoo_switcheroo(&mut self, a0: CastCx) -> CastResult {
        (self.kits.witch_doctor.cast_voodoo_switcheroo)(self, a0)
    }
    #[inline]
    pub fn clear_death_wards(&mut self, a0: Entity, a1: bool) {
        (self.kits.witch_doctor.clear_death_wards)(self, a0, a1)
    }
    #[inline]
    pub fn consume_grisgris(&mut self, a0: Entity) -> bool {
        (self.kits.witch_doctor.consume_grisgris)(self, a0)
    }
    #[inline]
    pub fn death_ward_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.witch_doctor.death_ward_begins)(self, a0)
    }
    #[inline]
    pub fn death_ward_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.witch_doctor.death_ward_ends)(self, a0, a1)
    }
    #[inline]
    pub fn death_ward_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.witch_doctor.death_ward_holds)(self, a0, a1)
    }
    #[inline]
    pub fn death_ward_shot_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.witch_doctor.death_ward_shot_impact)(self, a0, a1)
    }
    #[inline]
    pub fn maledict_spread_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.witch_doctor.maledict_spread_impact)(self, a0, a1)
    }
    #[inline]
    pub fn on_death_grisgris(&mut self, a0: Entity, a1: i32) {
        (self.kits.witch_doctor.on_death_grisgris)(self, a0, a1)
    }
    #[inline]
    pub fn paralyzing_cask_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.witch_doctor.paralyzing_cask_impact)(self, a0, a1)
    }
    #[inline]
    pub fn sync_shard_abilities(&mut self) {
        (self.kits.witch_doctor.sync_shard_abilities)(self)
    }
    #[inline]
    pub fn tick_maledict(&mut self, a0: Entity, a1: Modifier) {
        (self.kits.witch_doctor.tick_maledict)(self, a0, a1)
    }
    #[inline]
    pub fn tick_voodoo_restoration(&mut self, a0: Entity, a1: u8, a2: u32) {
        (self.kits.witch_doctor.tick_voodoo_restoration)(self, a0, a1, a2)
    }
    #[inline]
    pub fn tick_voodoo_restoration_heal(
        &mut self,
        a0: Entity,
        a1: Option<Entity>,
        a2: i32,
        a3: u8,
        a4: u32,
    ) {
        (self.kits.witch_doctor.tick_voodoo_restoration_heal)(self, a0, a1, a2, a3, a4)
    }
    #[inline]
    pub fn tick_witch_doctor(&mut self) {
        (self.kits.witch_doctor.tick_witch_doctor)(self)
    }
    #[inline]
    pub fn toggle_voodoo_restoration(&mut self, a0: CastCx) -> CastResult {
        (self.kits.witch_doctor.toggle_voodoo_restoration)(self, a0)
    }
    #[inline]
    pub fn voodoo_restoration_off(&mut self, a0: Entity) {
        (self.kits.witch_doctor.voodoo_restoration_off)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_maledict: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `witch_doctor::cast_maledict` invoked with stub KitCalls")
    },
    cast_paralyzing_cask: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `witch_doctor::cast_paralyzing_cask` invoked with stub KitCalls")
    },
    cast_voodoo_switcheroo: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `witch_doctor::cast_voodoo_switcheroo` invoked with stub KitCalls")
    },
    clear_death_wards: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `witch_doctor::clear_death_wards` invoked with stub KitCalls")
    },
    consume_grisgris: |_: &mut World, _: Entity| -> bool {
        panic!("kit call `witch_doctor::consume_grisgris` invoked with stub KitCalls")
    },
    death_ward_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `witch_doctor::death_ward_begins` invoked with stub KitCalls")
    },
    death_ward_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `witch_doctor::death_ward_ends` invoked with stub KitCalls")
    },
    death_ward_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `witch_doctor::death_ward_holds` invoked with stub KitCalls")
    },
    death_ward_shot_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `witch_doctor::death_ward_shot_impact` invoked with stub KitCalls")
    },
    maledict_spread_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `witch_doctor::maledict_spread_impact` invoked with stub KitCalls")
    },
    on_death_grisgris: |_: &mut World, _: Entity, _: i32| {
        panic!("kit call `witch_doctor::on_death_grisgris` invoked with stub KitCalls")
    },
    paralyzing_cask_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `witch_doctor::paralyzing_cask_impact` invoked with stub KitCalls")
    },
    sync_shard_abilities: |_: &mut World| {
        panic!("kit call `witch_doctor::sync_shard_abilities` invoked with stub KitCalls")
    },
    tick_maledict: |_: &mut World, _: Entity, _: Modifier| {
        panic!("kit call `witch_doctor::tick_maledict` invoked with stub KitCalls")
    },
    tick_voodoo_restoration: |_: &mut World, _: Entity, _: u8, _: u32| {
        panic!("kit call `witch_doctor::tick_voodoo_restoration` invoked with stub KitCalls")
    },
    tick_voodoo_restoration_heal: |_: &mut World,
                                   _: Entity,
                                   _: Option<Entity>,
                                   _: i32,
                                   _: u8,
                                   _: u32| {
        panic!("kit call `witch_doctor::tick_voodoo_restoration_heal` invoked with stub KitCalls")
    },
    tick_witch_doctor: |_: &mut World| {
        panic!("kit call `witch_doctor::tick_witch_doctor` invoked with stub KitCalls")
    },
    toggle_voodoo_restoration: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `witch_doctor::toggle_voodoo_restoration` invoked with stub KitCalls")
    },
    voodoo_restoration_off: |_: &mut World, _: Entity| {
        panic!("kit call `witch_doctor::voodoo_restoration_off` invoked with stub KitCalls")
    },
};
