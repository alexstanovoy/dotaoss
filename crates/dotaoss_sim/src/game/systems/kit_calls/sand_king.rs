//! Generated `KitCalls` table and forwarders for `sand_king`.

use crate::game::{CastCx, CastResult, Entity, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_burrowstrike: fn(&mut World, CastCx) -> CastResult,
    pub cast_epicenter: fn(&mut World, CastCx) -> CastResult,
    pub cast_sand_storm: fn(&mut World, CastCx) -> CastResult,
    pub cast_scorpion_strike: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_sand_king: fn(&mut World, Entity, Entity),
    pub on_death_sand_king: fn(&mut World, Entity),
    pub reset_sand_storm_fade: fn(&mut World, Entity),
    pub teardown_sand_king: fn(&mut World, Entity, bool),
    pub tick_sand_king: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_burrowstrike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.sand_king.cast_burrowstrike)(self, a0)
    }
    #[inline]
    pub fn cast_epicenter(&mut self, a0: CastCx) -> CastResult {
        (self.kits.sand_king.cast_epicenter)(self, a0)
    }
    #[inline]
    pub fn cast_sand_storm(&mut self, a0: CastCx) -> CastResult {
        (self.kits.sand_king.cast_sand_storm)(self, a0)
    }
    #[inline]
    pub fn cast_scorpion_strike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.sand_king.cast_scorpion_strike)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_sand_king(&mut self, a0: Entity, a1: Entity) {
        (self.kits.sand_king.on_attack_landed_sand_king)(self, a0, a1)
    }
    #[inline]
    pub fn on_death_sand_king(&mut self, a0: Entity) {
        (self.kits.sand_king.on_death_sand_king)(self, a0)
    }
    #[inline]
    pub fn reset_sand_storm_fade(&mut self, a0: Entity) {
        (self.kits.sand_king.reset_sand_storm_fade)(self, a0)
    }
    #[inline]
    pub fn teardown_sand_king(&mut self, a0: Entity, a1: bool) {
        (self.kits.sand_king.teardown_sand_king)(self, a0, a1)
    }
    #[inline]
    pub fn tick_sand_king(&mut self) {
        (self.kits.sand_king.tick_sand_king)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_burrowstrike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `sand_king::cast_burrowstrike` invoked with stub KitCalls")
    },
    cast_epicenter: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `sand_king::cast_epicenter` invoked with stub KitCalls")
    },
    cast_sand_storm: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `sand_king::cast_sand_storm` invoked with stub KitCalls")
    },
    cast_scorpion_strike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `sand_king::cast_scorpion_strike` invoked with stub KitCalls")
    },
    on_attack_landed_sand_king: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `sand_king::on_attack_landed_sand_king` invoked with stub KitCalls")
    },
    on_death_sand_king: |_: &mut World, _: Entity| {
        panic!("kit call `sand_king::on_death_sand_king` invoked with stub KitCalls")
    },
    reset_sand_storm_fade: |_: &mut World, _: Entity| {
        panic!("kit call `sand_king::reset_sand_storm_fade` invoked with stub KitCalls")
    },
    teardown_sand_king: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `sand_king::teardown_sand_king` invoked with stub KitCalls")
    },
    tick_sand_king: |_: &mut World| {
        panic!("kit call `sand_king::tick_sand_king` invoked with stub KitCalls")
    },
};
