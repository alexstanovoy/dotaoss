//! Generated `KitCalls` table and forwarders for `wisp`.

use crate::game::{CastCx, CastResult, Entity, Landed, World};
use dotaoss_proto::Inflictor;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_wisp_overcharge: fn(&mut World, CastCx) -> CastResult,
    pub cast_wisp_relocate: fn(&mut World, CastCx) -> CastResult,
    pub cast_wisp_spirits: fn(&mut World, CastCx) -> CastResult,
    pub cast_wisp_tether: fn(&mut World, CastCx) -> CastResult,
    pub cast_wisp_tether_break: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_wisp: fn(&mut World, Entity, Entity, Option<Inflictor>),
    pub on_damage_wisp: fn(&mut World, &[Landed]),
    pub teardown_wisp: fn(&mut World, Entity, bool),
    pub tick_wisp: fn(&mut World),
    pub toggle_wisp_spirits_in: fn(&mut World, CastCx) -> CastResult,
    pub toggle_wisp_spirits_out: fn(&mut World, CastCx) -> CastResult,
    pub wisp_spirits_radius: fn(&World, Entity) -> Option<i32>,
}

impl World {
    #[inline]
    pub fn cast_wisp_overcharge(&mut self, a0: CastCx) -> CastResult {
        (self.kits.wisp.cast_wisp_overcharge)(self, a0)
    }
    #[inline]
    pub fn cast_wisp_relocate(&mut self, a0: CastCx) -> CastResult {
        (self.kits.wisp.cast_wisp_relocate)(self, a0)
    }
    #[inline]
    pub fn cast_wisp_spirits(&mut self, a0: CastCx) -> CastResult {
        (self.kits.wisp.cast_wisp_spirits)(self, a0)
    }
    #[inline]
    pub fn cast_wisp_tether(&mut self, a0: CastCx) -> CastResult {
        (self.kits.wisp.cast_wisp_tether)(self, a0)
    }
    #[inline]
    pub fn cast_wisp_tether_break(&mut self, a0: CastCx) -> CastResult {
        (self.kits.wisp.cast_wisp_tether_break)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_wisp(&mut self, a0: Entity, a1: Entity, a2: Option<Inflictor>) {
        (self.kits.wisp.on_attack_landed_wisp)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_damage_wisp(&mut self, a0: &[Landed]) {
        (self.kits.wisp.on_damage_wisp)(self, a0)
    }
    #[inline]
    pub fn teardown_wisp(&mut self, a0: Entity, a1: bool) {
        (self.kits.wisp.teardown_wisp)(self, a0, a1)
    }
    #[inline]
    pub fn tick_wisp(&mut self) {
        (self.kits.wisp.tick_wisp)(self)
    }
    #[inline]
    pub fn toggle_wisp_spirits_in(&mut self, a0: CastCx) -> CastResult {
        (self.kits.wisp.toggle_wisp_spirits_in)(self, a0)
    }
    #[inline]
    pub fn toggle_wisp_spirits_out(&mut self, a0: CastCx) -> CastResult {
        (self.kits.wisp.toggle_wisp_spirits_out)(self, a0)
    }
    #[inline]
    pub fn wisp_spirits_radius(&self, a0: Entity) -> Option<i32> {
        (self.kits.wisp.wisp_spirits_radius)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_wisp_overcharge: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `wisp::cast_wisp_overcharge` invoked with stub KitCalls")
    },
    cast_wisp_relocate: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `wisp::cast_wisp_relocate` invoked with stub KitCalls")
    },
    cast_wisp_spirits: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `wisp::cast_wisp_spirits` invoked with stub KitCalls")
    },
    cast_wisp_tether: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `wisp::cast_wisp_tether` invoked with stub KitCalls")
    },
    cast_wisp_tether_break: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `wisp::cast_wisp_tether_break` invoked with stub KitCalls")
    },
    on_attack_landed_wisp: |_: &mut World, _: Entity, _: Entity, _: Option<Inflictor>| {
        panic!("kit call `wisp::on_attack_landed_wisp` invoked with stub KitCalls")
    },
    on_damage_wisp: |_: &mut World, _: &[Landed]| {
        panic!("kit call `wisp::on_damage_wisp` invoked with stub KitCalls")
    },
    teardown_wisp: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `wisp::teardown_wisp` invoked with stub KitCalls")
    },
    tick_wisp: |_: &mut World| panic!("kit call `wisp::tick_wisp` invoked with stub KitCalls"),
    toggle_wisp_spirits_in: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `wisp::toggle_wisp_spirits_in` invoked with stub KitCalls")
    },
    toggle_wisp_spirits_out: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `wisp::toggle_wisp_spirits_out` invoked with stub KitCalls")
    },
    wisp_spirits_radius: |_: &World, _: Entity| -> Option<i32> {
        panic!("kit call `wisp::wisp_spirits_radius` invoked with stub KitCalls")
    },
};
