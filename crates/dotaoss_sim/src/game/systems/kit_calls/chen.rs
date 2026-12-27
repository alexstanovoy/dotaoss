//! Generated `KitCalls` table and forwarders for `chen`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, TrackingProjectile, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_anoint: fn(&mut World, CastCx) -> CastResult,
    pub cast_divine_favor: fn(&mut World, CastCx) -> CastResult,
    pub cast_holy_persuasion: fn(&mut World, CastCx) -> CastResult,
    pub cast_martyrdom: fn(&mut World, CastCx) -> CastResult,
    pub cast_penitence: fn(&mut World, CastCx) -> CastResult,
    pub cast_zealot: fn(&mut World, CastCx) -> CastResult,
    pub hand_of_god_begins: fn(&mut World, CastCx) -> CastResult,
    pub hand_of_god_ends: fn(&mut World, Entity, Target),
    pub hand_of_god_holds: fn(&mut World, Entity, Target) -> bool,
    pub martyrdom_impact: fn(&mut World, Entity, TrackingProjectile),
    pub on_creep_dominated_chen: fn(&mut World, Entity, Entity),
    pub on_damage_chen_recall: fn(&mut World, &[crate::game::Landed]),
    pub spawn_initial_zealots: fn(&mut World),
    pub teardown_chen: fn(&mut World, Entity),
    pub tick_chen: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_anoint(&mut self, a0: CastCx) -> CastResult {
        (self.kits.chen.cast_anoint)(self, a0)
    }
    #[inline]
    pub fn cast_divine_favor(&mut self, a0: CastCx) -> CastResult {
        (self.kits.chen.cast_divine_favor)(self, a0)
    }
    #[inline]
    pub fn cast_holy_persuasion(&mut self, a0: CastCx) -> CastResult {
        (self.kits.chen.cast_holy_persuasion)(self, a0)
    }
    #[inline]
    pub fn cast_martyrdom(&mut self, a0: CastCx) -> CastResult {
        (self.kits.chen.cast_martyrdom)(self, a0)
    }
    #[inline]
    pub fn cast_penitence(&mut self, a0: CastCx) -> CastResult {
        (self.kits.chen.cast_penitence)(self, a0)
    }
    #[inline]
    pub fn cast_zealot(&mut self, a0: CastCx) -> CastResult {
        (self.kits.chen.cast_zealot)(self, a0)
    }
    #[inline]
    pub fn hand_of_god_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.chen.hand_of_god_begins)(self, a0)
    }
    #[inline]
    pub fn hand_of_god_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.chen.hand_of_god_ends)(self, a0, a1)
    }
    #[inline]
    pub fn hand_of_god_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.chen.hand_of_god_holds)(self, a0, a1)
    }
    #[inline]
    pub fn martyrdom_impact(&mut self, a0: Entity, a1: TrackingProjectile) {
        (self.kits.chen.martyrdom_impact)(self, a0, a1)
    }
    #[inline]
    pub fn on_creep_dominated_chen(&mut self, a0: Entity, a1: Entity) {
        (self.kits.chen.on_creep_dominated_chen)(self, a0, a1)
    }
    #[inline]
    pub fn on_damage_chen_recall(&mut self, a0: &[crate::game::Landed]) {
        (self.kits.chen.on_damage_chen_recall)(self, a0)
    }
    #[inline]
    pub fn spawn_initial_zealots(&mut self) {
        (self.kits.chen.spawn_initial_zealots)(self)
    }
    #[inline]
    pub fn teardown_chen(&mut self, a0: Entity) {
        (self.kits.chen.teardown_chen)(self, a0)
    }
    #[inline]
    pub fn tick_chen(&mut self) {
        (self.kits.chen.tick_chen)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_anoint: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `chen::cast_anoint` invoked with stub KitCalls")
    },
    cast_divine_favor: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `chen::cast_divine_favor` invoked with stub KitCalls")
    },
    cast_holy_persuasion: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `chen::cast_holy_persuasion` invoked with stub KitCalls")
    },
    cast_martyrdom: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `chen::cast_martyrdom` invoked with stub KitCalls")
    },
    cast_penitence: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `chen::cast_penitence` invoked with stub KitCalls")
    },
    cast_zealot: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `chen::cast_zealot` invoked with stub KitCalls")
    },
    hand_of_god_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `chen::hand_of_god_begins` invoked with stub KitCalls")
    },
    hand_of_god_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `chen::hand_of_god_ends` invoked with stub KitCalls")
    },
    hand_of_god_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `chen::hand_of_god_holds` invoked with stub KitCalls")
    },
    martyrdom_impact: |_: &mut World, _: Entity, _: TrackingProjectile| {
        panic!("kit call `chen::martyrdom_impact` invoked with stub KitCalls")
    },
    on_creep_dominated_chen: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `chen::on_creep_dominated_chen` invoked with stub KitCalls")
    },
    on_damage_chen_recall: |_: &mut World, _: &[crate::game::Landed]| {
        panic!("kit call `chen::on_damage_chen_recall` invoked with stub KitCalls")
    },
    spawn_initial_zealots: |_: &mut World| {
        panic!("kit call `chen::spawn_initial_zealots` invoked with stub KitCalls")
    },
    teardown_chen: |_: &mut World, _: Entity| {
        panic!("kit call `chen::teardown_chen` invoked with stub KitCalls")
    },
    tick_chen: |_: &mut World| panic!("kit call `chen::tick_chen` invoked with stub KitCalls"),
};
