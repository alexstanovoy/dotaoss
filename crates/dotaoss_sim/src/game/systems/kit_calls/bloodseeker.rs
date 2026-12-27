//! Generated `KitCalls` table and forwarders for `bloodseeker`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_blood_rite: fn(&mut World, CastCx) -> CastResult,
    pub cast_bloodrage: fn(&mut World, CastCx) -> CastResult,
    pub cast_rupture: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_bloodseeker: fn(&mut World, Entity, Entity),
    pub on_unit_death_bloodseeker: fn(&mut World, Entity, Option<Entity>),
    pub teardown_bloodseeker: fn(&mut World, Entity, bool),
    pub tick_bloodseeker: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_blood_rite(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bloodseeker.cast_blood_rite)(self, a0)
    }
    #[inline]
    pub fn cast_bloodrage(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bloodseeker.cast_bloodrage)(self, a0)
    }
    #[inline]
    pub fn cast_rupture(&mut self, a0: CastCx) -> CastResult {
        (self.kits.bloodseeker.cast_rupture)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_bloodseeker(&mut self, a0: Entity, a1: Entity) {
        (self.kits.bloodseeker.on_attack_landed_bloodseeker)(self, a0, a1)
    }
    #[inline]
    pub fn on_unit_death_bloodseeker(&mut self, a0: Entity, a1: Option<Entity>) {
        (self.kits.bloodseeker.on_unit_death_bloodseeker)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_bloodseeker(&mut self, a0: Entity, a1: bool) {
        (self.kits.bloodseeker.teardown_bloodseeker)(self, a0, a1)
    }
    #[inline]
    pub fn tick_bloodseeker(&mut self) {
        (self.kits.bloodseeker.tick_bloodseeker)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_blood_rite: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bloodseeker::cast_blood_rite` invoked with stub KitCalls")
    },
    cast_bloodrage: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bloodseeker::cast_bloodrage` invoked with stub KitCalls")
    },
    cast_rupture: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `bloodseeker::cast_rupture` invoked with stub KitCalls")
    },
    on_attack_landed_bloodseeker: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `bloodseeker::on_attack_landed_bloodseeker` invoked with stub KitCalls")
    },
    on_unit_death_bloodseeker: |_: &mut World, _: Entity, _: Option<Entity>| {
        panic!("kit call `bloodseeker::on_unit_death_bloodseeker` invoked with stub KitCalls")
    },
    teardown_bloodseeker: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `bloodseeker::teardown_bloodseeker` invoked with stub KitCalls")
    },
    tick_bloodseeker: |_: &mut World| {
        panic!("kit call `bloodseeker::tick_bloodseeker` invoked with stub KitCalls")
    },
};
