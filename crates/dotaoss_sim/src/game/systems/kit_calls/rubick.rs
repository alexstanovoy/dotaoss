//! Generated `KitCalls` table and forwarders for `rubick`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, RemovalReason, World};
use dotaoss_proto::AbilityId as Ab;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub bounce_blocked_fade_bolt: fn(&mut World, CastCx),
    pub cast_fade_bolt: fn(&mut World, CastCx) -> CastResult,
    pub cast_telekinesis: fn(&mut World, CastCx) -> CastResult,
    pub cast_telekinesis_land: fn(&mut World, CastCx) -> CastResult,
    pub cast_telekinesis_land_self: fn(&mut World, CastCx) -> CastResult,
    pub on_telekinesis_removed: fn(&mut World, Entity, RemovalReason),
    pub shard_throws_ally: fn(&World, Entity, Ab, Entity) -> bool,
    pub teardown_rubick: fn(&mut World, Entity),
    pub tick_rubick: fn(&mut World),
}

impl World {
    #[inline]
    pub fn bounce_blocked_fade_bolt(&mut self, a0: CastCx) {
        (self.kits.rubick.bounce_blocked_fade_bolt)(self, a0)
    }
    #[inline]
    pub fn cast_fade_bolt(&mut self, a0: CastCx) -> CastResult {
        (self.kits.rubick.cast_fade_bolt)(self, a0)
    }
    #[inline]
    pub fn cast_telekinesis(&mut self, a0: CastCx) -> CastResult {
        (self.kits.rubick.cast_telekinesis)(self, a0)
    }
    #[inline]
    pub fn cast_telekinesis_land(&mut self, a0: CastCx) -> CastResult {
        (self.kits.rubick.cast_telekinesis_land)(self, a0)
    }
    #[inline]
    pub fn cast_telekinesis_land_self(&mut self, a0: CastCx) -> CastResult {
        (self.kits.rubick.cast_telekinesis_land_self)(self, a0)
    }
    #[inline]
    pub fn on_telekinesis_removed(&mut self, a0: Entity, a1: RemovalReason) {
        (self.kits.rubick.on_telekinesis_removed)(self, a0, a1)
    }
    #[inline]
    pub fn shard_throws_ally(&self, a0: Entity, a1: Ab, a2: Entity) -> bool {
        (self.kits.rubick.shard_throws_ally)(self, a0, a1, a2)
    }
    #[inline]
    pub fn teardown_rubick(&mut self, a0: Entity) {
        (self.kits.rubick.teardown_rubick)(self, a0)
    }
    #[inline]
    pub fn tick_rubick(&mut self) {
        (self.kits.rubick.tick_rubick)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    bounce_blocked_fade_bolt: |_: &mut World, _: CastCx| {
        panic!("kit call `rubick::bounce_blocked_fade_bolt` invoked with stub KitCalls")
    },
    cast_fade_bolt: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `rubick::cast_fade_bolt` invoked with stub KitCalls")
    },
    cast_telekinesis: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `rubick::cast_telekinesis` invoked with stub KitCalls")
    },
    cast_telekinesis_land: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `rubick::cast_telekinesis_land` invoked with stub KitCalls")
    },
    cast_telekinesis_land_self: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `rubick::cast_telekinesis_land_self` invoked with stub KitCalls")
    },
    on_telekinesis_removed: |_: &mut World, _: Entity, _: RemovalReason| {
        panic!("kit call `rubick::on_telekinesis_removed` invoked with stub KitCalls")
    },
    shard_throws_ally: |_: &World, _: Entity, _: Ab, _: Entity| -> bool {
        panic!("kit call `rubick::shard_throws_ally` invoked with stub KitCalls")
    },
    teardown_rubick: |_: &mut World, _: Entity| {
        panic!("kit call `rubick::teardown_rubick` invoked with stub KitCalls")
    },
    tick_rubick: |_: &mut World| {
        panic!("kit call `rubick::tick_rubick` invoked with stub KitCalls")
    },
};
