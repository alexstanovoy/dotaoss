//! Generated `KitCalls` table and forwarders for `arc_warden`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::{RuneKind, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_flux: fn(&mut World, CastCx) -> CastResult,
    pub cast_magnetic_field: fn(&mut World, CastCx) -> CastResult,
    pub cast_spark_wraith: fn(&mut World, CastCx) -> CastResult,
    pub cast_tempest_double: fn(&mut World, CastCx) -> CastResult,
    pub copy_current_pools: fn(&mut World, Entity, Entity),
    pub field_double: fn(&mut World, Entity, Vec2) -> Option<Entity>,
    pub hand_double_spells_to: fn(&mut World, Entity, Entity),
    pub on_rune_arc_warden: fn(&mut World, Entity, RuneKind),
    pub screen_attacks_at_magnetic_fields: fn(&mut World),
    pub teardown_arc_warden: fn(&mut World, Entity),
    pub tick_arc_warden: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_flux(&mut self, a0: CastCx) -> CastResult {
        (self.kits.arc_warden.cast_flux)(self, a0)
    }
    #[inline]
    pub fn cast_magnetic_field(&mut self, a0: CastCx) -> CastResult {
        (self.kits.arc_warden.cast_magnetic_field)(self, a0)
    }
    #[inline]
    pub fn cast_spark_wraith(&mut self, a0: CastCx) -> CastResult {
        (self.kits.arc_warden.cast_spark_wraith)(self, a0)
    }
    #[inline]
    pub fn cast_tempest_double(&mut self, a0: CastCx) -> CastResult {
        (self.kits.arc_warden.cast_tempest_double)(self, a0)
    }
    #[inline]
    pub fn copy_current_pools(&mut self, a0: Entity, a1: Entity) {
        (self.kits.arc_warden.copy_current_pools)(self, a0, a1)
    }
    #[inline]
    pub fn field_double(&mut self, a0: Entity, a1: Vec2) -> Option<Entity> {
        (self.kits.arc_warden.field_double)(self, a0, a1)
    }
    #[inline]
    pub fn hand_double_spells_to(&mut self, a0: Entity, a1: Entity) {
        (self.kits.arc_warden.hand_double_spells_to)(self, a0, a1)
    }
    #[inline]
    pub fn on_rune_arc_warden(&mut self, a0: Entity, a1: RuneKind) {
        (self.kits.arc_warden.on_rune_arc_warden)(self, a0, a1)
    }
    #[inline]
    pub fn screen_attacks_at_magnetic_fields(&mut self) {
        (self.kits.arc_warden.screen_attacks_at_magnetic_fields)(self)
    }
    #[inline]
    pub fn teardown_arc_warden(&mut self, a0: Entity) {
        (self.kits.arc_warden.teardown_arc_warden)(self, a0)
    }
    #[inline]
    pub fn tick_arc_warden(&mut self) {
        (self.kits.arc_warden.tick_arc_warden)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_flux: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `arc_warden::cast_flux` invoked with stub KitCalls")
    },
    cast_magnetic_field: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `arc_warden::cast_magnetic_field` invoked with stub KitCalls")
    },
    cast_spark_wraith: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `arc_warden::cast_spark_wraith` invoked with stub KitCalls")
    },
    cast_tempest_double: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `arc_warden::cast_tempest_double` invoked with stub KitCalls")
    },
    copy_current_pools: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `arc_warden::copy_current_pools` invoked with stub KitCalls")
    },
    field_double: |_: &mut World, _: Entity, _: Vec2| -> Option<Entity> {
        panic!("kit call `arc_warden::field_double` invoked with stub KitCalls")
    },
    hand_double_spells_to: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `arc_warden::hand_double_spells_to` invoked with stub KitCalls")
    },
    on_rune_arc_warden: |_: &mut World, _: Entity, _: RuneKind| {
        panic!("kit call `arc_warden::on_rune_arc_warden` invoked with stub KitCalls")
    },
    screen_attacks_at_magnetic_fields: |_: &mut World| {
        panic!(
            "kit call `arc_warden::screen_attacks_at_magnetic_fields` invoked with stub KitCalls"
        )
    },
    teardown_arc_warden: |_: &mut World, _: Entity| {
        panic!("kit call `arc_warden::teardown_arc_warden` invoked with stub KitCalls")
    },
    tick_arc_warden: |_: &mut World| {
        panic!("kit call `arc_warden::tick_arc_warden` invoked with stub KitCalls")
    },
};
