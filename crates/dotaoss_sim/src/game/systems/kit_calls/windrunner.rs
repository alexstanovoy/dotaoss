//! Generated `KitCalls` table and forwarders for `windrunner`.

use crate::engine::Entity;
use crate::game::systems::windrunner::PowershotArrow;
use crate::game::{CastCx, CastResult, TrackingProjectile, World};
use dotaoss_proto::{AbilityId as Ab, Target};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub can_focus_fire_at: fn(&World, Entity, Entity) -> bool,
    pub cast_focusfire: fn(&mut World, CastCx) -> CastResult,
    pub cast_gale_force: fn(&mut World, CastCx) -> CastResult,
    pub cast_shackleshot: fn(&mut World, CastCx) -> CastResult,
    pub cast_windrun: fn(&mut World, CastCx) -> CastResult,
    pub end_powershot_flight: fn(&mut World, &PowershotArrow),
    pub on_ability_cast_windrunner: fn(&mut World, Entity, Ab),
    pub on_attack_landed_windrunner: fn(&mut World, Entity),
    pub on_unit_death_windrunner: fn(&mut World, Entity),
    pub powershot_begins: fn(&mut World, CastCx) -> CastResult,
    pub powershot_during: fn(&mut World, Entity, Target) -> bool,
    pub powershot_fires: fn(&mut World, Entity, Target),
    pub shackleshot_impact: fn(&mut World, Entity, TrackingProjectile),
    pub teardown_windrunner: fn(&mut World, Entity, bool),
    pub tick_windrunner: fn(&mut World),
}

impl World {
    #[inline]
    pub fn can_focus_fire_at(&self, a0: Entity, a1: Entity) -> bool {
        (self.kits.windrunner.can_focus_fire_at)(self, a0, a1)
    }
    #[inline]
    pub fn cast_focusfire(&mut self, a0: CastCx) -> CastResult {
        (self.kits.windrunner.cast_focusfire)(self, a0)
    }
    #[inline]
    pub fn cast_gale_force(&mut self, a0: CastCx) -> CastResult {
        (self.kits.windrunner.cast_gale_force)(self, a0)
    }
    #[inline]
    pub fn cast_shackleshot(&mut self, a0: CastCx) -> CastResult {
        (self.kits.windrunner.cast_shackleshot)(self, a0)
    }
    #[inline]
    pub fn cast_windrun(&mut self, a0: CastCx) -> CastResult {
        (self.kits.windrunner.cast_windrun)(self, a0)
    }
    #[inline]
    pub fn end_powershot_flight(&mut self, a0: &PowershotArrow) {
        (self.kits.windrunner.end_powershot_flight)(self, a0)
    }
    #[inline]
    pub fn on_ability_cast_windrunner(&mut self, a0: Entity, a1: Ab) {
        (self.kits.windrunner.on_ability_cast_windrunner)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_windrunner(&mut self, a0: Entity) {
        (self.kits.windrunner.on_attack_landed_windrunner)(self, a0)
    }
    #[inline]
    pub fn on_unit_death_windrunner(&mut self, a0: Entity) {
        (self.kits.windrunner.on_unit_death_windrunner)(self, a0)
    }
    #[inline]
    pub fn powershot_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.windrunner.powershot_begins)(self, a0)
    }
    #[inline]
    pub fn powershot_during(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.windrunner.powershot_during)(self, a0, a1)
    }
    #[inline]
    pub fn powershot_fires(&mut self, a0: Entity, a1: Target) {
        (self.kits.windrunner.powershot_fires)(self, a0, a1)
    }
    #[inline]
    pub fn shackleshot_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.windrunner.shackleshot_impact)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_windrunner(&mut self, a0: Entity, a1: bool) {
        (self.kits.windrunner.teardown_windrunner)(self, a0, a1)
    }
    #[inline]
    pub fn tick_windrunner(&mut self) {
        (self.kits.windrunner.tick_windrunner)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    can_focus_fire_at: |_: &World, _: Entity, _: Entity| -> bool {
        panic!("kit call `windrunner::can_focus_fire_at` invoked with stub KitCalls")
    },
    cast_focusfire: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `windrunner::cast_focusfire` invoked with stub KitCalls")
    },
    cast_gale_force: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `windrunner::cast_gale_force` invoked with stub KitCalls")
    },
    cast_shackleshot: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `windrunner::cast_shackleshot` invoked with stub KitCalls")
    },
    cast_windrun: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `windrunner::cast_windrun` invoked with stub KitCalls")
    },
    end_powershot_flight: |_: &mut World, _: &PowershotArrow| {
        panic!("kit call `windrunner::end_powershot_flight` invoked with stub KitCalls")
    },
    on_ability_cast_windrunner: |_: &mut World, _: Entity, _: Ab| {
        panic!("kit call `windrunner::on_ability_cast_windrunner` invoked with stub KitCalls")
    },
    on_attack_landed_windrunner: |_: &mut World, _: Entity| {
        panic!("kit call `windrunner::on_attack_landed_windrunner` invoked with stub KitCalls")
    },
    on_unit_death_windrunner: |_: &mut World, _: Entity| {
        panic!("kit call `windrunner::on_unit_death_windrunner` invoked with stub KitCalls")
    },
    powershot_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `windrunner::powershot_begins` invoked with stub KitCalls")
    },
    powershot_during: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `windrunner::powershot_during` invoked with stub KitCalls")
    },
    powershot_fires: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `windrunner::powershot_fires` invoked with stub KitCalls")
    },
    shackleshot_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `windrunner::shackleshot_impact` invoked with stub KitCalls")
    },
    teardown_windrunner: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `windrunner::teardown_windrunner` invoked with stub KitCalls")
    },
    tick_windrunner: |_: &mut World| {
        panic!("kit call `windrunner::tick_windrunner` invoked with stub KitCalls")
    },
};
