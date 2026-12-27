//! Generated `KitCalls` table and forwarders for `juggernaut`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_blade_fury: fn(&mut World, CastCx) -> CastResult,
    pub cast_healing_ward: fn(&mut World, CastCx) -> CastResult,
    pub has_blade_fury: fn(&World, Entity) -> bool,
    pub has_omnislash: fn(&World, Entity) -> bool,
    pub on_blade_dance_crit_landed: fn(&mut World, Entity, &Landed),
    pub on_blocked_omnislash: fn(&mut World, CastCx),
    pub on_cast_omnislash: fn(&mut World, CastCx) -> CastResult,
    pub on_damage_juggernaut: fn(&mut World, &[Landed]),
    pub teardown_juggernaut: fn(&mut World, Entity),
    pub tick_juggernaut: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_blade_fury(&mut self, a0: CastCx) -> CastResult {
        (self.kits.juggernaut.cast_blade_fury)(self, a0)
    }
    #[inline]
    pub fn cast_healing_ward(&mut self, a0: CastCx) -> CastResult {
        (self.kits.juggernaut.cast_healing_ward)(self, a0)
    }
    #[inline]
    pub fn has_blade_fury(&self, a0: Entity) -> bool {
        (self.kits.juggernaut.has_blade_fury)(self, a0)
    }
    #[inline]
    pub fn has_omnislash(&self, a0: Entity) -> bool {
        (self.kits.juggernaut.has_omnislash)(self, a0)
    }
    #[inline]
    pub fn on_blade_dance_crit_landed(&mut self, a0: Entity, a1: &Landed) {
        (self.kits.juggernaut.on_blade_dance_crit_landed)(self, a0, a1)
    }
    #[inline]
    pub fn on_blocked_omnislash(&mut self, a0: CastCx) {
        (self.kits.juggernaut.on_blocked_omnislash)(self, a0)
    }
    #[inline]
    pub fn on_cast_omnislash(&mut self, a0: CastCx) -> CastResult {
        (self.kits.juggernaut.on_cast_omnislash)(self, a0)
    }
    #[inline]
    pub fn on_damage_juggernaut(&mut self, a0: &[Landed]) {
        (self.kits.juggernaut.on_damage_juggernaut)(self, a0)
    }
    #[inline]
    pub fn teardown_juggernaut(&mut self, a0: Entity) {
        (self.kits.juggernaut.teardown_juggernaut)(self, a0)
    }
    #[inline]
    pub fn tick_juggernaut(&mut self) {
        (self.kits.juggernaut.tick_juggernaut)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_blade_fury: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `juggernaut::cast_blade_fury` invoked with stub KitCalls")
    },
    cast_healing_ward: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `juggernaut::cast_healing_ward` invoked with stub KitCalls")
    },
    has_blade_fury: |_: &World, _: Entity| -> bool {
        panic!("kit call `juggernaut::has_blade_fury` invoked with stub KitCalls")
    },
    has_omnislash: |_: &World, _: Entity| -> bool {
        panic!("kit call `juggernaut::has_omnislash` invoked with stub KitCalls")
    },
    on_blade_dance_crit_landed: |_: &mut World, _: Entity, _: &Landed| {
        panic!("kit call `juggernaut::on_blade_dance_crit_landed` invoked with stub KitCalls")
    },
    on_blocked_omnislash: |_: &mut World, _: CastCx| {
        panic!("kit call `juggernaut::on_blocked_omnislash` invoked with stub KitCalls")
    },
    on_cast_omnislash: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `juggernaut::on_cast_omnislash` invoked with stub KitCalls")
    },
    on_damage_juggernaut: |_: &mut World, _: &[Landed]| {
        panic!("kit call `juggernaut::on_damage_juggernaut` invoked with stub KitCalls")
    },
    teardown_juggernaut: |_: &mut World, _: Entity| {
        panic!("kit call `juggernaut::teardown_juggernaut` invoked with stub KitCalls")
    },
    tick_juggernaut: |_: &mut World| {
        panic!("kit call `juggernaut::tick_juggernaut` invoked with stub KitCalls")
    },
};
