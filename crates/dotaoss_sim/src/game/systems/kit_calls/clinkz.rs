//! Generated `KitCalls` table and forwarders for `clinkz`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, HitEffect, World};
use dotaoss_proto::{Fixed, Target, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub break_skeleton_walk: fn(&mut World, Entity),
    pub burning_barrage_ends: fn(&mut World, Entity, Target),
    pub burning_barrage_holds: fn(&mut World, Entity, Target) -> bool,
    pub cast_burning_army: fn(&mut World, CastCx) -> CastResult,
    pub cast_burning_barrage: fn(&mut World, CastCx) -> CastResult,
    pub cast_death_pact: fn(&mut World, CastCx) -> CastResult,
    pub cast_searing_arrows: fn(&mut World, CastCx) -> CastResult,
    pub cast_skeleton_walk: fn(&mut World, CastCx) -> CastResult,
    pub cast_strafe: fn(&mut World, CastCx) -> CastResult,
    pub coordinate_skeleton_archers: fn(&mut World, Entity, Entity),
    pub end_death_pact: fn(&mut World, Entity),
    pub end_skeleton_walk: fn(&mut World, Entity),
    pub maybe_consume_searing_arrows: fn(&mut World, Entity, Entity) -> HitEffect,
    pub on_attack_landed_clinkz: fn(&mut World, Entity, Entity),
    pub searing_multishot: fn(&mut World, Entity, Entity, i32),
    pub swept_hit: fn(&World, Entity, Vec2, Vec2, Fixed) -> bool,
    pub teardown_clinkz: fn(&mut World, Entity, bool),
    pub tick_clinkz: fn(&mut World),
}

impl World {
    #[inline]
    pub fn break_skeleton_walk(&mut self, a0: Entity) {
        (self.kits.clinkz.break_skeleton_walk)(self, a0)
    }
    #[inline]
    pub fn burning_barrage_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.clinkz.burning_barrage_ends)(self, a0, a1)
    }
    #[inline]
    pub fn burning_barrage_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.clinkz.burning_barrage_holds)(self, a0, a1)
    }
    #[inline]
    pub fn cast_burning_army(&mut self, a0: CastCx) -> CastResult {
        (self.kits.clinkz.cast_burning_army)(self, a0)
    }
    #[inline]
    pub fn cast_burning_barrage(&mut self, a0: CastCx) -> CastResult {
        (self.kits.clinkz.cast_burning_barrage)(self, a0)
    }
    #[inline]
    pub fn cast_death_pact(&mut self, a0: CastCx) -> CastResult {
        (self.kits.clinkz.cast_death_pact)(self, a0)
    }
    #[inline]
    pub fn cast_searing_arrows(&mut self, a0: CastCx) -> CastResult {
        (self.kits.clinkz.cast_searing_arrows)(self, a0)
    }
    #[inline]
    pub fn cast_skeleton_walk(&mut self, a0: CastCx) -> CastResult {
        (self.kits.clinkz.cast_skeleton_walk)(self, a0)
    }
    #[inline]
    pub fn cast_strafe(&mut self, a0: CastCx) -> CastResult {
        (self.kits.clinkz.cast_strafe)(self, a0)
    }
    #[inline]
    pub fn coordinate_skeleton_archers(&mut self, a0: Entity, a1: Entity) {
        (self.kits.clinkz.coordinate_skeleton_archers)(self, a0, a1)
    }
    #[inline]
    pub fn end_death_pact(&mut self, a0: Entity) {
        (self.kits.clinkz.end_death_pact)(self, a0)
    }
    #[inline]
    pub fn end_skeleton_walk(&mut self, a0: Entity) {
        (self.kits.clinkz.end_skeleton_walk)(self, a0)
    }
    #[inline]
    pub fn maybe_consume_searing_arrows(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.clinkz.maybe_consume_searing_arrows)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_clinkz(&mut self, a0: Entity, a1: Entity) {
        (self.kits.clinkz.on_attack_landed_clinkz)(self, a0, a1)
    }
    #[inline]
    pub fn searing_multishot(&mut self, a0: Entity, a1: Entity, a2: i32) {
        (self.kits.clinkz.searing_multishot)(self, a0, a1, a2)
    }
    #[inline]
    pub fn swept_hit(&self, a0: Entity, a1: Vec2, a2: Vec2, a3: Fixed) -> bool {
        (self.kits.clinkz.swept_hit)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn teardown_clinkz(&mut self, a0: Entity, a1: bool) {
        (self.kits.clinkz.teardown_clinkz)(self, a0, a1)
    }
    #[inline]
    pub fn tick_clinkz(&mut self) {
        (self.kits.clinkz.tick_clinkz)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    break_skeleton_walk: |_: &mut World, _: Entity| {
        panic!("kit call `clinkz::break_skeleton_walk` invoked with stub KitCalls")
    },
    burning_barrage_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `clinkz::burning_barrage_ends` invoked with stub KitCalls")
    },
    burning_barrage_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `clinkz::burning_barrage_holds` invoked with stub KitCalls")
    },
    cast_burning_army: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `clinkz::cast_burning_army` invoked with stub KitCalls")
    },
    cast_burning_barrage: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `clinkz::cast_burning_barrage` invoked with stub KitCalls")
    },
    cast_death_pact: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `clinkz::cast_death_pact` invoked with stub KitCalls")
    },
    cast_searing_arrows: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `clinkz::cast_searing_arrows` invoked with stub KitCalls")
    },
    cast_skeleton_walk: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `clinkz::cast_skeleton_walk` invoked with stub KitCalls")
    },
    cast_strafe: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `clinkz::cast_strafe` invoked with stub KitCalls")
    },
    coordinate_skeleton_archers: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `clinkz::coordinate_skeleton_archers` invoked with stub KitCalls")
    },
    end_death_pact: |_: &mut World, _: Entity| {
        panic!("kit call `clinkz::end_death_pact` invoked with stub KitCalls")
    },
    end_skeleton_walk: |_: &mut World, _: Entity| {
        panic!("kit call `clinkz::end_skeleton_walk` invoked with stub KitCalls")
    },
    maybe_consume_searing_arrows: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!("kit call `clinkz::maybe_consume_searing_arrows` invoked with stub KitCalls")
    },
    on_attack_landed_clinkz: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `clinkz::on_attack_landed_clinkz` invoked with stub KitCalls")
    },
    searing_multishot: |_: &mut World, _: Entity, _: Entity, _: i32| {
        panic!("kit call `clinkz::searing_multishot` invoked with stub KitCalls")
    },
    swept_hit: |_: &World, _: Entity, _: Vec2, _: Vec2, _: Fixed| -> bool {
        panic!("kit call `clinkz::swept_hit` invoked with stub KitCalls")
    },
    teardown_clinkz: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `clinkz::teardown_clinkz` invoked with stub KitCalls")
    },
    tick_clinkz: |_: &mut World| {
        panic!("kit call `clinkz::tick_clinkz` invoked with stub KitCalls")
    },
};
