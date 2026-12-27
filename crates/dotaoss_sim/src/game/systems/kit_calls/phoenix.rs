//! Generated `KitCalls` table and forwarders for `phoenix`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::AbilityId as Ab;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub anchor_supernova_passengers: fn(&mut World),
    pub can_cast_sun_ray_in_supernova: fn(&World, Entity) -> bool,
    pub cast_fire_spirits: fn(&mut World, CastCx) -> CastResult,
    pub cast_icarus_dive: fn(&mut World, CastCx) -> CastResult,
    pub cast_icarus_dive_stop: fn(&mut World, CastCx) -> CastResult,
    pub cast_launch_fire_spirit: fn(&mut World, CastCx) -> CastResult,
    pub cast_sun_ray: fn(&mut World, CastCx) -> CastResult,
    pub cast_sun_ray_stop: fn(&mut World, CastCx) -> CastResult,
    pub cast_sun_ray_toggle_move: fn(&mut World, CastCx) -> CastResult,
    pub cast_supernova: fn(&mut World, CastCx) -> CastResult,
    pub finish_phoenix_slot_cast: fn(&mut World, Entity, Ab),
    pub remember_supernova_killer: fn(&mut World, Entity, Option<Entity>),
    pub swap_ability_slot_in: fn(&mut World, Entity, Ab, Ab) -> u32,
    pub swap_ability_slot_out: fn(&mut World, Entity, Ab, Ab, u32),
    pub teardown_phoenix: fn(&mut World, Entity, bool),
    pub tick_phoenix: fn(&mut World),
}

impl World {
    #[inline]
    pub fn anchor_supernova_passengers(&mut self) {
        (self.kits.phoenix.anchor_supernova_passengers)(self)
    }
    #[inline]
    pub fn can_cast_sun_ray_in_supernova(&self, a0: Entity) -> bool {
        (self.kits.phoenix.can_cast_sun_ray_in_supernova)(self, a0)
    }
    #[inline]
    pub fn cast_fire_spirits(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phoenix.cast_fire_spirits)(self, a0)
    }
    #[inline]
    pub fn cast_icarus_dive(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phoenix.cast_icarus_dive)(self, a0)
    }
    #[inline]
    pub fn cast_icarus_dive_stop(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phoenix.cast_icarus_dive_stop)(self, a0)
    }
    #[inline]
    pub fn cast_launch_fire_spirit(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phoenix.cast_launch_fire_spirit)(self, a0)
    }
    #[inline]
    pub fn cast_sun_ray(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phoenix.cast_sun_ray)(self, a0)
    }
    #[inline]
    pub fn cast_sun_ray_stop(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phoenix.cast_sun_ray_stop)(self, a0)
    }
    #[inline]
    pub fn cast_sun_ray_toggle_move(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phoenix.cast_sun_ray_toggle_move)(self, a0)
    }
    #[inline]
    pub fn cast_supernova(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phoenix.cast_supernova)(self, a0)
    }
    #[inline]
    pub fn finish_phoenix_slot_cast(&mut self, a0: Entity, a1: Ab) {
        (self.kits.phoenix.finish_phoenix_slot_cast)(self, a0, a1)
    }
    #[inline]
    pub fn remember_supernova_killer(&mut self, a0: Entity, a1: Option<Entity>) {
        (self.kits.phoenix.remember_supernova_killer)(self, a0, a1)
    }
    #[inline]
    pub fn swap_ability_slot_in(&mut self, a0: Entity, a1: Ab, a2: Ab) -> u32 {
        (self.kits.phoenix.swap_ability_slot_in)(self, a0, a1, a2)
    }
    #[inline]
    pub fn swap_ability_slot_out(&mut self, a0: Entity, a1: Ab, a2: Ab, a3: u32) {
        (self.kits.phoenix.swap_ability_slot_out)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn teardown_phoenix(&mut self, a0: Entity, a1: bool) {
        (self.kits.phoenix.teardown_phoenix)(self, a0, a1)
    }
    #[inline]
    pub fn tick_phoenix(&mut self) {
        (self.kits.phoenix.tick_phoenix)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    anchor_supernova_passengers: |_: &mut World| {
        panic!("kit call `phoenix::anchor_supernova_passengers` invoked with stub KitCalls")
    },
    can_cast_sun_ray_in_supernova: |_: &World, _: Entity| -> bool {
        panic!("kit call `phoenix::can_cast_sun_ray_in_supernova` invoked with stub KitCalls")
    },
    cast_fire_spirits: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phoenix::cast_fire_spirits` invoked with stub KitCalls")
    },
    cast_icarus_dive: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phoenix::cast_icarus_dive` invoked with stub KitCalls")
    },
    cast_icarus_dive_stop: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phoenix::cast_icarus_dive_stop` invoked with stub KitCalls")
    },
    cast_launch_fire_spirit: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phoenix::cast_launch_fire_spirit` invoked with stub KitCalls")
    },
    cast_sun_ray: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phoenix::cast_sun_ray` invoked with stub KitCalls")
    },
    cast_sun_ray_stop: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phoenix::cast_sun_ray_stop` invoked with stub KitCalls")
    },
    cast_sun_ray_toggle_move: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phoenix::cast_sun_ray_toggle_move` invoked with stub KitCalls")
    },
    cast_supernova: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phoenix::cast_supernova` invoked with stub KitCalls")
    },
    finish_phoenix_slot_cast: |_: &mut World, _: Entity, _: Ab| {
        panic!("kit call `phoenix::finish_phoenix_slot_cast` invoked with stub KitCalls")
    },
    remember_supernova_killer: |_: &mut World, _: Entity, _: Option<Entity>| {
        panic!("kit call `phoenix::remember_supernova_killer` invoked with stub KitCalls")
    },
    swap_ability_slot_in: |_: &mut World, _: Entity, _: Ab, _: Ab| -> u32 {
        panic!("kit call `phoenix::swap_ability_slot_in` invoked with stub KitCalls")
    },
    swap_ability_slot_out: |_: &mut World, _: Entity, _: Ab, _: Ab, _: u32| {
        panic!("kit call `phoenix::swap_ability_slot_out` invoked with stub KitCalls")
    },
    teardown_phoenix: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `phoenix::teardown_phoenix` invoked with stub KitCalls")
    },
    tick_phoenix: |_: &mut World| {
        panic!("kit call `phoenix::tick_phoenix` invoked with stub KitCalls")
    },
};
