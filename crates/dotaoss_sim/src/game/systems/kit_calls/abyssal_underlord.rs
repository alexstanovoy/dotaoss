//! Generated `KitCalls` table and forwarders for `abyssal_underlord`.

use crate::game::{CastCx, CastResult, Entity, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_dark_portal: fn(&mut World, CastCx) -> CastResult,
    pub cast_firestorm: fn(&mut World, CastCx) -> CastResult,
    pub cast_pit_of_malice: fn(&mut World, CastCx) -> CastResult,
    pub clear_wave_hero_modifiers: fn(&mut World, Entity, bool),
    pub on_ally_teleport_raid_boss: fn(&mut World, Entity, bool),
    pub on_death_underlord: fn(&mut World, Entity),
    pub teardown_underlord: fn(&mut World, Entity, bool),
    pub tick_underlord: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_dark_portal(&mut self, a0: CastCx) -> CastResult {
        (self.kits.abyssal_underlord.cast_dark_portal)(self, a0)
    }
    #[inline]
    pub fn cast_firestorm(&mut self, a0: CastCx) -> CastResult {
        (self.kits.abyssal_underlord.cast_firestorm)(self, a0)
    }
    #[inline]
    pub fn cast_pit_of_malice(&mut self, a0: CastCx) -> CastResult {
        (self.kits.abyssal_underlord.cast_pit_of_malice)(self, a0)
    }
    #[inline]
    pub fn clear_wave_hero_modifiers(&mut self, a0: Entity, a1: bool) {
        (self.kits.abyssal_underlord.clear_wave_hero_modifiers)(self, a0, a1)
    }
    #[inline]
    pub fn on_ally_teleport_raid_boss(&mut self, a0: Entity, a1: bool) {
        (self.kits.abyssal_underlord.on_ally_teleport_raid_boss)(self, a0, a1)
    }
    #[inline]
    pub fn on_death_underlord(&mut self, a0: Entity) {
        (self.kits.abyssal_underlord.on_death_underlord)(self, a0)
    }
    #[inline]
    pub fn teardown_underlord(&mut self, a0: Entity, a1: bool) {
        (self.kits.abyssal_underlord.teardown_underlord)(self, a0, a1)
    }
    #[inline]
    pub fn tick_underlord(&mut self) {
        (self.kits.abyssal_underlord.tick_underlord)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_dark_portal: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `abyssal_underlord::cast_dark_portal` invoked with stub KitCalls")
    },
    cast_firestorm: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `abyssal_underlord::cast_firestorm` invoked with stub KitCalls")
    },
    cast_pit_of_malice: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `abyssal_underlord::cast_pit_of_malice` invoked with stub KitCalls")
    },
    clear_wave_hero_modifiers: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `abyssal_underlord::clear_wave_hero_modifiers` invoked with stub KitCalls")
    },
    on_ally_teleport_raid_boss: |_: &mut World, _: Entity, _: bool| {
        panic!(
            "kit call `abyssal_underlord::on_ally_teleport_raid_boss` invoked with stub KitCalls"
        )
    },
    on_death_underlord: |_: &mut World, _: Entity| {
        panic!("kit call `abyssal_underlord::on_death_underlord` invoked with stub KitCalls")
    },
    teardown_underlord: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `abyssal_underlord::teardown_underlord` invoked with stub KitCalls")
    },
    tick_underlord: |_: &mut World| {
        panic!("kit call `abyssal_underlord::tick_underlord` invoked with stub KitCalls")
    },
};
