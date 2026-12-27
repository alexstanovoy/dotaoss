//! Generated `KitCalls` table and forwarders for `riki`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Event, GroundZone, World};
use dotaoss_proto::{Target, Team};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub apply_backstab_hit: fn(&mut World, Entity, Entity, bool),
    pub apply_smoke_screen: fn(&mut World, &GroundZone),
    pub award_cloak_and_dagger_xp:
        fn(&mut World, Option<usize>, Team, Option<usize>, &mut Vec<Event>),
    pub break_cloak_and_dagger: fn(&mut World, Entity),
    pub can_backstab: fn(&World, Entity, Entity) -> bool,
    pub cast_blink_strike: fn(&mut World, CastCx) -> CastResult,
    pub cast_smoke_screen: fn(&mut World, CastCx) -> CastResult,
    pub is_backstab_angle: fn(&World, Entity, Entity) -> bool,
    pub teardown_tricks: fn(&mut World, Entity),
    pub tick_riki: fn(&mut World),
    pub tricks_begins: fn(&mut World, CastCx) -> CastResult,
    pub tricks_during: fn(&mut World, Entity, Target) -> bool,
    pub tricks_ends: fn(&mut World, Entity, Target),
}

impl World {
    #[inline]
    pub fn apply_backstab_hit(&mut self, a0: Entity, a1: Entity, a2: bool) {
        (self.kits.riki.apply_backstab_hit)(self, a0, a1, a2)
    }
    #[inline]
    pub fn apply_smoke_screen(&mut self, a0: &GroundZone) {
        (self.kits.riki.apply_smoke_screen)(self, a0)
    }
    #[inline]
    pub fn award_cloak_and_dagger_xp(
        &mut self,
        a0: Option<usize>,
        a1: Team,
        a2: Option<usize>,
        a3: &mut Vec<Event>,
    ) {
        (self.kits.riki.award_cloak_and_dagger_xp)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn break_cloak_and_dagger(&mut self, a0: Entity) {
        (self.kits.riki.break_cloak_and_dagger)(self, a0)
    }
    #[inline]
    pub fn can_backstab(&self, a0: Entity, a1: Entity) -> bool {
        (self.kits.riki.can_backstab)(self, a0, a1)
    }
    #[inline]
    pub fn cast_blink_strike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.riki.cast_blink_strike)(self, a0)
    }
    #[inline]
    pub fn cast_smoke_screen(&mut self, a0: CastCx) -> CastResult {
        (self.kits.riki.cast_smoke_screen)(self, a0)
    }
    #[inline]
    pub fn is_backstab_angle(&self, a0: Entity, a1: Entity) -> bool {
        (self.kits.riki.is_backstab_angle)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_tricks(&mut self, a0: Entity) {
        (self.kits.riki.teardown_tricks)(self, a0)
    }
    #[inline]
    pub fn tick_riki(&mut self) {
        (self.kits.riki.tick_riki)(self)
    }
    #[inline]
    pub fn tricks_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.riki.tricks_begins)(self, a0)
    }
    #[inline]
    pub fn tricks_during(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.riki.tricks_during)(self, a0, a1)
    }
    #[inline]
    pub fn tricks_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.riki.tricks_ends)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    apply_backstab_hit: |_: &mut World, _: Entity, _: Entity, _: bool| {
        panic!("kit call `riki::apply_backstab_hit` invoked with stub KitCalls")
    },
    apply_smoke_screen: |_: &mut World, _: &GroundZone| {
        panic!("kit call `riki::apply_smoke_screen` invoked with stub KitCalls")
    },
    award_cloak_and_dagger_xp: |_: &mut World,
                                _: Option<usize>,
                                _: Team,
                                _: Option<usize>,
                                _: &mut Vec<Event>| {
        panic!("kit call `riki::award_cloak_and_dagger_xp` invoked with stub KitCalls")
    },
    break_cloak_and_dagger: |_: &mut World, _: Entity| {
        panic!("kit call `riki::break_cloak_and_dagger` invoked with stub KitCalls")
    },
    can_backstab: |_: &World, _: Entity, _: Entity| -> bool {
        panic!("kit call `riki::can_backstab` invoked with stub KitCalls")
    },
    cast_blink_strike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `riki::cast_blink_strike` invoked with stub KitCalls")
    },
    cast_smoke_screen: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `riki::cast_smoke_screen` invoked with stub KitCalls")
    },
    is_backstab_angle: |_: &World, _: Entity, _: Entity| -> bool {
        panic!("kit call `riki::is_backstab_angle` invoked with stub KitCalls")
    },
    teardown_tricks: |_: &mut World, _: Entity| {
        panic!("kit call `riki::teardown_tricks` invoked with stub KitCalls")
    },
    tick_riki: |_: &mut World| panic!("kit call `riki::tick_riki` invoked with stub KitCalls"),
    tricks_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `riki::tricks_begins` invoked with stub KitCalls")
    },
    tricks_during: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `riki::tricks_during` invoked with stub KitCalls")
    },
    tricks_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `riki::tricks_ends` invoked with stub KitCalls")
    },
};
