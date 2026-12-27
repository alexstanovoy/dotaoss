//! Generated `KitCalls` table and forwarders for `phantom_lancer`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::Vec2;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_doppelganger: fn(&mut World, CastCx) -> CastResult,
    pub cast_juxtapose: fn(&mut World, CastCx) -> CastResult,
    pub cast_spirit_lance: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_phantom_lancer: fn(&mut World, Entity, Entity),
    pub on_spirit_lance_impact:
        fn(&mut World, Entity, Entity, Vec2, crate::game::SpiritLanceSummon),
    pub snapshot_illusory_armaments: fn(&mut World, Entity, Entity),
    pub teardown_phantom_lancer: fn(&mut World, Entity),
    pub tick_phantom_lancer: fn(&mut World),
    pub tick_rush_trackers: fn(&mut World, bool),
    pub toggle_phantom_rush: fn(&mut World, CastCx) -> CastResult,
}

impl World {
    #[inline]
    pub fn cast_doppelganger(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phantom_lancer.cast_doppelganger)(self, a0)
    }
    #[inline]
    pub fn cast_juxtapose(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phantom_lancer.cast_juxtapose)(self, a0)
    }
    #[inline]
    pub fn cast_spirit_lance(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phantom_lancer.cast_spirit_lance)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_phantom_lancer(&mut self, a0: Entity, a1: Entity) {
        (self.kits.phantom_lancer.on_attack_landed_phantom_lancer)(self, a0, a1)
    }
    #[inline]
    pub fn on_spirit_lance_impact(
        &mut self,
        a0: Entity,
        a1: Entity,
        a2: Vec2,
        a3: crate::game::SpiritLanceSummon,
    ) {
        (self.kits.phantom_lancer.on_spirit_lance_impact)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn snapshot_illusory_armaments(&mut self, a0: Entity, a1: Entity) {
        (self.kits.phantom_lancer.snapshot_illusory_armaments)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_phantom_lancer(&mut self, a0: Entity) {
        (self.kits.phantom_lancer.teardown_phantom_lancer)(self, a0)
    }
    #[inline]
    pub fn tick_phantom_lancer(&mut self) {
        (self.kits.phantom_lancer.tick_phantom_lancer)(self)
    }
    #[inline]
    pub fn tick_rush_trackers(&mut self, a0: bool) {
        (self.kits.phantom_lancer.tick_rush_trackers)(self, a0)
    }
    #[inline]
    pub fn toggle_phantom_rush(&mut self, a0: CastCx) -> CastResult {
        (self.kits.phantom_lancer.toggle_phantom_rush)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_doppelganger: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phantom_lancer::cast_doppelganger` invoked with stub KitCalls")
    },
    cast_juxtapose: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phantom_lancer::cast_juxtapose` invoked with stub KitCalls")
    },
    cast_spirit_lance: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phantom_lancer::cast_spirit_lance` invoked with stub KitCalls")
    },
    on_attack_landed_phantom_lancer: |_: &mut World, _: Entity, _: Entity| {
        panic!(
            "kit call `phantom_lancer::on_attack_landed_phantom_lancer` invoked with stub KitCalls"
        )
    },
    on_spirit_lance_impact: |_: &mut World,
                             _: Entity,
                             _: Entity,
                             _: Vec2,
                             _: crate::game::SpiritLanceSummon| {
        panic!("kit call `phantom_lancer::on_spirit_lance_impact` invoked with stub KitCalls")
    },
    snapshot_illusory_armaments: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `phantom_lancer::snapshot_illusory_armaments` invoked with stub KitCalls")
    },
    teardown_phantom_lancer: |_: &mut World, _: Entity| {
        panic!("kit call `phantom_lancer::teardown_phantom_lancer` invoked with stub KitCalls")
    },
    tick_phantom_lancer: |_: &mut World| {
        panic!("kit call `phantom_lancer::tick_phantom_lancer` invoked with stub KitCalls")
    },
    tick_rush_trackers: |_: &mut World, _: bool| {
        panic!("kit call `phantom_lancer::tick_rush_trackers` invoked with stub KitCalls")
    },
    toggle_phantom_rush: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `phantom_lancer::toggle_phantom_rush` invoked with stub KitCalls")
    },
};
