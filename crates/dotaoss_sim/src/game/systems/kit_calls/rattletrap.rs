//! Generated `KitCalls` table and forwarders for `rattletrap`.

use crate::engine::Entity;
use crate::game::systems::rattletrap::RocketImpact;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::{Team, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_battery_assault: fn(&mut World, CastCx) -> CastResult,
    pub cast_hookshot: fn(&mut World, CastCx) -> CastResult,
    pub cast_jetpack: fn(&mut World, CastCx) -> CastResult,
    pub cast_jetpack_toggle: fn(&mut World, CastCx) -> CastResult,
    pub cast_overclocking: fn(&mut World, CastCx) -> CastResult,
    pub cast_power_cogs: fn(&mut World, CastCx) -> CastResult,
    pub cast_rocket_flare: fn(&mut World, CastCx) -> CastResult,
    pub clear_cog_push: fn(&mut World, Entity),
    pub consume_chainmail: fn(&mut World, Entity),
    pub end_cog_push: fn(&mut World, Entity),
    pub impact_rocket: fn(&mut World, Entity, Team, Vec2, RocketImpact),
    pub land_jetpack: fn(&mut World, Entity),
    pub latch_hookshot: fn(&mut World, &crate::game::GroundWave, Entity),
    pub on_attack_landed_rattletrap: fn(&mut World, Entity, Entity),
    pub on_overclocking_expired: fn(&mut World, Entity),
    pub rocket_flight_vision: fn(&mut World, Team, Vec2, &mut RocketImpact),
    pub teardown_rattletrap: fn(&mut World, Entity, bool),
    pub tick_rattletrap: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_battery_assault(&mut self, a0: CastCx) -> CastResult {
        (self.kits.rattletrap.cast_battery_assault)(self, a0)
    }
    #[inline]
    pub fn cast_hookshot(&mut self, a0: CastCx) -> CastResult {
        (self.kits.rattletrap.cast_hookshot)(self, a0)
    }
    #[inline]
    pub fn cast_jetpack(&mut self, a0: CastCx) -> CastResult {
        (self.kits.rattletrap.cast_jetpack)(self, a0)
    }
    #[inline]
    pub fn cast_jetpack_toggle(&mut self, a0: CastCx) -> CastResult {
        (self.kits.rattletrap.cast_jetpack_toggle)(self, a0)
    }
    #[inline]
    pub fn cast_overclocking(&mut self, a0: CastCx) -> CastResult {
        (self.kits.rattletrap.cast_overclocking)(self, a0)
    }
    #[inline]
    pub fn cast_power_cogs(&mut self, a0: CastCx) -> CastResult {
        (self.kits.rattletrap.cast_power_cogs)(self, a0)
    }
    #[inline]
    pub fn cast_rocket_flare(&mut self, a0: CastCx) -> CastResult {
        (self.kits.rattletrap.cast_rocket_flare)(self, a0)
    }
    #[inline]
    pub fn clear_cog_push(&mut self, a0: Entity) {
        (self.kits.rattletrap.clear_cog_push)(self, a0)
    }
    #[inline]
    pub fn consume_chainmail(&mut self, a0: Entity) {
        (self.kits.rattletrap.consume_chainmail)(self, a0)
    }
    #[inline]
    pub fn end_cog_push(&mut self, a0: Entity) {
        (self.kits.rattletrap.end_cog_push)(self, a0)
    }
    #[inline]
    pub fn impact_rocket(&mut self, a0: Entity, a1: Team, a2: Vec2, a3: RocketImpact) {
        (self.kits.rattletrap.impact_rocket)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn land_jetpack(&mut self, a0: Entity) {
        (self.kits.rattletrap.land_jetpack)(self, a0)
    }
    #[inline]
    pub fn latch_hookshot(&mut self, a0: &crate::game::GroundWave, a1: Entity) {
        (self.kits.rattletrap.latch_hookshot)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_rattletrap(&mut self, a0: Entity, a1: Entity) {
        (self.kits.rattletrap.on_attack_landed_rattletrap)(self, a0, a1)
    }
    #[inline]
    pub fn on_overclocking_expired(&mut self, a0: Entity) {
        (self.kits.rattletrap.on_overclocking_expired)(self, a0)
    }
    #[inline]
    pub fn rocket_flight_vision(&mut self, a0: Team, a1: Vec2, a2: &mut RocketImpact) {
        (self.kits.rattletrap.rocket_flight_vision)(self, a0, a1, a2)
    }
    #[inline]
    pub fn teardown_rattletrap(&mut self, a0: Entity, a1: bool) {
        (self.kits.rattletrap.teardown_rattletrap)(self, a0, a1)
    }
    #[inline]
    pub fn tick_rattletrap(&mut self) {
        (self.kits.rattletrap.tick_rattletrap)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_battery_assault: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `rattletrap::cast_battery_assault` invoked with stub KitCalls")
    },
    cast_hookshot: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `rattletrap::cast_hookshot` invoked with stub KitCalls")
    },
    cast_jetpack: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `rattletrap::cast_jetpack` invoked with stub KitCalls")
    },
    cast_jetpack_toggle: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `rattletrap::cast_jetpack_toggle` invoked with stub KitCalls")
    },
    cast_overclocking: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `rattletrap::cast_overclocking` invoked with stub KitCalls")
    },
    cast_power_cogs: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `rattletrap::cast_power_cogs` invoked with stub KitCalls")
    },
    cast_rocket_flare: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `rattletrap::cast_rocket_flare` invoked with stub KitCalls")
    },
    clear_cog_push: |_: &mut World, _: Entity| {
        panic!("kit call `rattletrap::clear_cog_push` invoked with stub KitCalls")
    },
    consume_chainmail: |_: &mut World, _: Entity| {
        panic!("kit call `rattletrap::consume_chainmail` invoked with stub KitCalls")
    },
    end_cog_push: |_: &mut World, _: Entity| {
        panic!("kit call `rattletrap::end_cog_push` invoked with stub KitCalls")
    },
    impact_rocket: |_: &mut World, _: Entity, _: Team, _: Vec2, _: RocketImpact| {
        panic!("kit call `rattletrap::impact_rocket` invoked with stub KitCalls")
    },
    land_jetpack: |_: &mut World, _: Entity| {
        panic!("kit call `rattletrap::land_jetpack` invoked with stub KitCalls")
    },
    latch_hookshot: |_: &mut World, _: &crate::game::GroundWave, _: Entity| {
        panic!("kit call `rattletrap::latch_hookshot` invoked with stub KitCalls")
    },
    on_attack_landed_rattletrap: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `rattletrap::on_attack_landed_rattletrap` invoked with stub KitCalls")
    },
    on_overclocking_expired: |_: &mut World, _: Entity| {
        panic!("kit call `rattletrap::on_overclocking_expired` invoked with stub KitCalls")
    },
    rocket_flight_vision: |_: &mut World, _: Team, _: Vec2, _: &mut RocketImpact| {
        panic!("kit call `rattletrap::rocket_flight_vision` invoked with stub KitCalls")
    },
    teardown_rattletrap: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `rattletrap::teardown_rattletrap` invoked with stub KitCalls")
    },
    tick_rattletrap: |_: &mut World| {
        panic!("kit call `rattletrap::tick_rattletrap` invoked with stub KitCalls")
    },
};
