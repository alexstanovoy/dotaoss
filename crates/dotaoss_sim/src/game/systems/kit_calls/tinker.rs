//! Generated `KitCalls` table and forwarders for `tinker`.

use crate::engine::Entity;
use crate::game::systems::tinker::WarpFlare;
use crate::game::{CastCx, CastResult, TrackingProjectile, World};
use dotaoss_proto::{Target, Team, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_deploy_turrets: fn(&mut World, CastCx) -> CastResult,
    pub cast_laser: fn(&mut World, CastCx) -> CastResult,
    pub cast_march_of_the_machines: fn(&mut World, CastCx) -> CastResult,
    pub cast_warp_grenade: fn(&mut World, CastCx) -> CastResult,
    pub keen_anchor_and_aim: fn(&World, Entity, usize, Target) -> Option<(Team, Entity, Vec2)>,
    pub keen_teleport_begins: fn(&mut World, CastCx) -> CastResult,
    pub keen_teleport_cancels: fn(&mut World, Entity, Target),
    pub keen_teleport_completes: fn(&mut World, Entity, Target),
    pub keen_teleport_holds: fn(&mut World, Entity, Target) -> bool,
    pub land_turret_zone: fn(&mut World, &crate::game::GroundZone, u8, bool),
    pub rearm_begins: fn(&mut World, CastCx) -> CastResult,
    pub rearm_cancels: fn(&mut World, Entity, Target),
    pub rearm_completes: fn(&mut World, Entity, Target),
    pub rearm_holds: fn(&mut World, Entity, Target) -> bool,
    pub teardown_tinker: fn(&mut World, Entity, bool),
    pub tick_tinker: fn(&mut World),
    pub warp_flare_impact: fn(&mut World, Entity, TrackingProjectile, WarpFlare),
}

impl World {
    #[inline]
    pub fn cast_deploy_turrets(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tinker.cast_deploy_turrets)(self, a0)
    }
    #[inline]
    pub fn cast_laser(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tinker.cast_laser)(self, a0)
    }
    #[inline]
    pub fn cast_march_of_the_machines(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tinker.cast_march_of_the_machines)(self, a0)
    }
    #[inline]
    pub fn cast_warp_grenade(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tinker.cast_warp_grenade)(self, a0)
    }
    #[inline]
    pub fn keen_anchor_and_aim(
        &self,
        a0: Entity,
        a1: usize,
        a2: Target,
    ) -> Option<(Team, Entity, Vec2)> {
        (self.kits.tinker.keen_anchor_and_aim)(self, a0, a1, a2)
    }
    #[inline]
    pub fn keen_teleport_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tinker.keen_teleport_begins)(self, a0)
    }
    #[inline]
    pub fn keen_teleport_cancels(&mut self, a0: Entity, a1: Target) {
        (self.kits.tinker.keen_teleport_cancels)(self, a0, a1)
    }
    #[inline]
    pub fn keen_teleport_completes(&mut self, a0: Entity, a1: Target) {
        (self.kits.tinker.keen_teleport_completes)(self, a0, a1)
    }
    #[inline]
    pub fn keen_teleport_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.tinker.keen_teleport_holds)(self, a0, a1)
    }
    #[inline]
    pub fn land_turret_zone(&mut self, a0: &crate::game::GroundZone, a1: u8, a2: bool) {
        (self.kits.tinker.land_turret_zone)(self, a0, a1, a2)
    }
    #[inline]
    pub fn rearm_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tinker.rearm_begins)(self, a0)
    }
    #[inline]
    pub fn rearm_cancels(&mut self, a0: Entity, a1: Target) {
        (self.kits.tinker.rearm_cancels)(self, a0, a1)
    }
    #[inline]
    pub fn rearm_completes(&mut self, a0: Entity, a1: Target) {
        (self.kits.tinker.rearm_completes)(self, a0, a1)
    }
    #[inline]
    pub fn rearm_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.tinker.rearm_holds)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_tinker(&mut self, a0: Entity, a1: bool) {
        (self.kits.tinker.teardown_tinker)(self, a0, a1)
    }
    #[inline]
    pub fn tick_tinker(&mut self) {
        (self.kits.tinker.tick_tinker)(self)
    }
    #[inline]
    pub fn warp_flare_impact(&mut self, a0: Entity, a1: TrackingProjectile, a2: WarpFlare) {
        (self.kits.tinker.warp_flare_impact)(self, a0, a1, a2)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_deploy_turrets: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tinker::cast_deploy_turrets` invoked with stub KitCalls")
    },
    cast_laser: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tinker::cast_laser` invoked with stub KitCalls")
    },
    cast_march_of_the_machines: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tinker::cast_march_of_the_machines` invoked with stub KitCalls")
    },
    cast_warp_grenade: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tinker::cast_warp_grenade` invoked with stub KitCalls")
    },
    keen_anchor_and_aim: |_: &World,
                          _: Entity,
                          _: usize,
                          _: Target|
     -> Option<(Team, Entity, Vec2)> {
        panic!("kit call `tinker::keen_anchor_and_aim` invoked with stub KitCalls")
    },
    keen_teleport_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tinker::keen_teleport_begins` invoked with stub KitCalls")
    },
    keen_teleport_cancels: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `tinker::keen_teleport_cancels` invoked with stub KitCalls")
    },
    keen_teleport_completes: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `tinker::keen_teleport_completes` invoked with stub KitCalls")
    },
    keen_teleport_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `tinker::keen_teleport_holds` invoked with stub KitCalls")
    },
    land_turret_zone: |_: &mut World, _: &crate::game::GroundZone, _: u8, _: bool| {
        panic!("kit call `tinker::land_turret_zone` invoked with stub KitCalls")
    },
    rearm_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tinker::rearm_begins` invoked with stub KitCalls")
    },
    rearm_cancels: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `tinker::rearm_cancels` invoked with stub KitCalls")
    },
    rearm_completes: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `tinker::rearm_completes` invoked with stub KitCalls")
    },
    rearm_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `tinker::rearm_holds` invoked with stub KitCalls")
    },
    teardown_tinker: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `tinker::teardown_tinker` invoked with stub KitCalls")
    },
    tick_tinker: |_: &mut World| {
        panic!("kit call `tinker::tick_tinker` invoked with stub KitCalls")
    },
    warp_flare_impact: |_: &mut World, _: Entity, _: TrackingProjectile, _: WarpFlare| {
        panic!("kit call `tinker::warp_flare_impact` invoked with stub KitCalls")
    },
};
