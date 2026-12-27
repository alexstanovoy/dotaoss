//! Generated `KitCalls` table and forwarders for `snapfire`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::{Fixed, Target, Team};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_firesnap_cookie: fn(&mut World, CastCx) -> CastResult,
    pub cast_gobble_up: fn(&mut World, CastCx) -> CastResult,
    pub cast_lil_shredder: fn(&mut World, CastCx) -> CastResult,
    pub cast_scatterblast: fn(&mut World, CastCx) -> CastResult,
    pub cast_spit_creep: fn(&mut World, CastCx) -> CastResult,
    pub consume_lil_shredder_shot: fn(&mut World, Entity, i32) -> Option<(i32, i16, u32, u8)>,
    pub fire_lil_shredder_extra_targets:
        fn(&mut World, Entity, Entity, u8, crate::game::systems::actions::Swing, Option<Fixed>),
    pub land_cookie_projectile:
        fn(&mut World, Entity, crate::game::TrackingProjectile, usize, Team, bool),
    pub mortimer_kisses_begins: fn(&mut World, CastCx) -> CastResult,
    pub mortimer_kisses_during: fn(&mut World, Entity, Target) -> bool,
    pub mortimer_kisses_ends: fn(&mut World, Entity, Target),
    pub teardown_snapfire: fn(&mut World, Entity, bool),
    pub tick_snapfire: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_firesnap_cookie(&mut self, a0: CastCx) -> CastResult {
        (self.kits.snapfire.cast_firesnap_cookie)(self, a0)
    }
    #[inline]
    pub fn cast_gobble_up(&mut self, a0: CastCx) -> CastResult {
        (self.kits.snapfire.cast_gobble_up)(self, a0)
    }
    #[inline]
    pub fn cast_lil_shredder(&mut self, a0: CastCx) -> CastResult {
        (self.kits.snapfire.cast_lil_shredder)(self, a0)
    }
    #[inline]
    pub fn cast_scatterblast(&mut self, a0: CastCx) -> CastResult {
        (self.kits.snapfire.cast_scatterblast)(self, a0)
    }
    #[inline]
    pub fn cast_spit_creep(&mut self, a0: CastCx) -> CastResult {
        (self.kits.snapfire.cast_spit_creep)(self, a0)
    }
    #[inline]
    pub fn consume_lil_shredder_shot(
        &mut self,
        a0: Entity,
        a1: i32,
    ) -> Option<(i32, i16, u32, u8)> {
        (self.kits.snapfire.consume_lil_shredder_shot)(self, a0, a1)
    }
    #[inline]
    pub fn fire_lil_shredder_extra_targets(
        &mut self,
        a0: Entity,
        a1: Entity,
        a2: u8,
        a3: crate::game::systems::actions::Swing,
        a4: Option<Fixed>,
    ) {
        (self.kits.snapfire.fire_lil_shredder_extra_targets)(self, a0, a1, a2, a3, a4)
    }
    #[inline]
    pub fn land_cookie_projectile(
        &mut self,
        a0: Entity,
        a1: crate::game::TrackingProjectile,
        a2: usize,
        a3: Team,
        a4: bool,
    ) {
        (self.kits.snapfire.land_cookie_projectile)(self, a0, a1, a2, a3, a4)
    }
    #[inline]
    pub fn mortimer_kisses_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.snapfire.mortimer_kisses_begins)(self, a0)
    }
    #[inline]
    pub fn mortimer_kisses_during(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.snapfire.mortimer_kisses_during)(self, a0, a1)
    }
    #[inline]
    pub fn mortimer_kisses_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.snapfire.mortimer_kisses_ends)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_snapfire(&mut self, a0: Entity, a1: bool) {
        (self.kits.snapfire.teardown_snapfire)(self, a0, a1)
    }
    #[inline]
    pub fn tick_snapfire(&mut self) {
        (self.kits.snapfire.tick_snapfire)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_firesnap_cookie: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `snapfire::cast_firesnap_cookie` invoked with stub KitCalls")
    },
    cast_gobble_up: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `snapfire::cast_gobble_up` invoked with stub KitCalls")
    },
    cast_lil_shredder: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `snapfire::cast_lil_shredder` invoked with stub KitCalls")
    },
    cast_scatterblast: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `snapfire::cast_scatterblast` invoked with stub KitCalls")
    },
    cast_spit_creep: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `snapfire::cast_spit_creep` invoked with stub KitCalls")
    },
    consume_lil_shredder_shot: |_: &mut World, _: Entity, _: i32| -> Option<(i32, i16, u32, u8)> {
        panic!("kit call `snapfire::consume_lil_shredder_shot` invoked with stub KitCalls")
    },
    fire_lil_shredder_extra_targets: |_: &mut World,
                                      _: Entity,
                                      _: Entity,
                                      _: u8,
                                      _: crate::game::systems::actions::Swing,
                                      _: Option<Fixed>| {
        panic!("kit call `snapfire::fire_lil_shredder_extra_targets` invoked with stub KitCalls")
    },
    land_cookie_projectile: |_: &mut World,
                             _: Entity,
                             _: crate::game::TrackingProjectile,
                             _: usize,
                             _: Team,
                             _: bool| {
        panic!("kit call `snapfire::land_cookie_projectile` invoked with stub KitCalls")
    },
    mortimer_kisses_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `snapfire::mortimer_kisses_begins` invoked with stub KitCalls")
    },
    mortimer_kisses_during: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `snapfire::mortimer_kisses_during` invoked with stub KitCalls")
    },
    mortimer_kisses_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `snapfire::mortimer_kisses_ends` invoked with stub KitCalls")
    },
    teardown_snapfire: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `snapfire::teardown_snapfire` invoked with stub KitCalls")
    },
    tick_snapfire: |_: &mut World| {
        panic!("kit call `snapfire::tick_snapfire` invoked with stub KitCalls")
    },
};
