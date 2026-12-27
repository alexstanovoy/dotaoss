//! Generated `KitCalls` table and forwarders for `invoker`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Drift, World};
use core::num::NonZeroU8;
use dotaoss_core::Lv;
use dotaoss_proto::{AbilityId as Ab, UpgradeKind};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub after_learning: fn(&mut World, Entity, Ab),
    pub cast_exort: fn(&mut World, CastCx) -> CastResult,
    pub cast_invoke: fn(&mut World, CastCx) -> CastResult,
    pub cast_quas: fn(&mut World, CastCx) -> CastResult,
    pub cast_wex: fn(&mut World, CastCx) -> CastResult,
    pub choose_upgrade: fn(&mut World, Entity, UpgradeKind, NonZeroU8) -> Result<(), Drift>,
    pub chosen_upgrade_option: fn(&World, Entity, UpgradeKind) -> u8,
    pub invoked_int: fn(&World, Entity, &Lv) -> i32,
    pub orb_level: fn(&World, Entity, Ab) -> u8,
    pub refresh_orb_modifiers: fn(&mut World, Entity),
    pub teardown_invoker: fn(&mut World, Entity),
    pub tick_invoker: fn(&mut World),
    pub tick_orb_bonuses: fn(&mut World),
}

impl World {
    #[inline]
    pub fn after_learning(&mut self, a0: Entity, a1: Ab) {
        (self.kits.invoker.after_learning)(self, a0, a1)
    }
    #[inline]
    pub fn cast_exort(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker.cast_exort)(self, a0)
    }
    #[inline]
    pub fn cast_invoke(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker.cast_invoke)(self, a0)
    }
    #[inline]
    pub fn cast_quas(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker.cast_quas)(self, a0)
    }
    #[inline]
    pub fn cast_wex(&mut self, a0: CastCx) -> CastResult {
        (self.kits.invoker.cast_wex)(self, a0)
    }
    #[inline]
    pub fn choose_upgrade(
        &mut self,
        a0: Entity,
        a1: UpgradeKind,
        a2: NonZeroU8,
    ) -> Result<(), Drift> {
        (self.kits.invoker.choose_upgrade)(self, a0, a1, a2)
    }
    #[inline]
    pub fn chosen_upgrade_option(&self, a0: Entity, a1: UpgradeKind) -> u8 {
        (self.kits.invoker.chosen_upgrade_option)(self, a0, a1)
    }
    #[inline]
    pub fn invoked_int(&self, a0: Entity, a1: &Lv) -> i32 {
        (self.kits.invoker.invoked_int)(self, a0, a1)
    }
    #[inline]
    pub fn orb_level(&self, a0: Entity, a1: Ab) -> u8 {
        (self.kits.invoker.orb_level)(self, a0, a1)
    }
    #[inline]
    pub fn refresh_orb_modifiers(&mut self, a0: Entity) {
        (self.kits.invoker.refresh_orb_modifiers)(self, a0)
    }
    #[inline]
    pub fn teardown_invoker(&mut self, a0: Entity) {
        (self.kits.invoker.teardown_invoker)(self, a0)
    }
    #[inline]
    pub fn tick_invoker(&mut self) {
        (self.kits.invoker.tick_invoker)(self)
    }
    #[inline]
    pub fn tick_orb_bonuses(&mut self) {
        (self.kits.invoker.tick_orb_bonuses)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    after_learning: |_: &mut World, _: Entity, _: Ab| {
        panic!("kit call `invoker::after_learning` invoked with stub KitCalls")
    },
    cast_exort: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker::cast_exort` invoked with stub KitCalls")
    },
    cast_invoke: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker::cast_invoke` invoked with stub KitCalls")
    },
    cast_quas: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker::cast_quas` invoked with stub KitCalls")
    },
    cast_wex: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `invoker::cast_wex` invoked with stub KitCalls")
    },
    choose_upgrade: |_: &mut World, _: Entity, _: UpgradeKind, _: NonZeroU8| -> Result<(), Drift> {
        panic!("kit call `invoker::choose_upgrade` invoked with stub KitCalls")
    },
    chosen_upgrade_option: |_: &World, _: Entity, _: UpgradeKind| -> u8 {
        panic!("kit call `invoker::chosen_upgrade_option` invoked with stub KitCalls")
    },
    invoked_int: |_: &World, _: Entity, _: &Lv| -> i32 {
        panic!("kit call `invoker::invoked_int` invoked with stub KitCalls")
    },
    orb_level: |_: &World, _: Entity, _: Ab| -> u8 {
        panic!("kit call `invoker::orb_level` invoked with stub KitCalls")
    },
    refresh_orb_modifiers: |_: &mut World, _: Entity| {
        panic!("kit call `invoker::refresh_orb_modifiers` invoked with stub KitCalls")
    },
    teardown_invoker: |_: &mut World, _: Entity| {
        panic!("kit call `invoker::teardown_invoker` invoked with stub KitCalls")
    },
    tick_invoker: |_: &mut World| {
        panic!("kit call `invoker::tick_invoker` invoked with stub KitCalls")
    },
    tick_orb_bonuses: |_: &mut World| {
        panic!("kit call `invoker::tick_orb_bonuses` invoked with stub KitCalls")
    },
};
