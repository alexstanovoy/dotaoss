//! Generated `KitCalls` table and forwarders for `batrider`.

use crate::engine::Entity;
use crate::game::systems::batrider::FlamingLasso;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::{Team, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_firefly: fn(&mut World, CastCx) -> CastResult,
    pub cast_flamebreak: fn(&mut World, CastCx) -> CastResult,
    pub cast_flaming_lasso: fn(&mut World, CastCx) -> CastResult,
    pub cast_sticky_napalm: fn(&mut World, CastCx) -> CastResult,
    pub constrain_lasso_positions: fn(&mut World),
    pub explode_flamebreak: fn(&mut World, Entity, Team, Vec2, usize),
    pub on_attack_landed_batrider: fn(&mut World, Entity, Entity, &Landed),
    pub on_damage_batrider: fn(&mut World, &[Landed]),
    pub release_lasso: fn(&mut World, FlamingLasso),
    pub teardown_batrider: fn(&mut World, Entity, bool),
    pub tick_batrider: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_firefly(&mut self, a0: CastCx) -> CastResult {
        (self.kits.batrider.cast_firefly)(self, a0)
    }
    #[inline]
    pub fn cast_flamebreak(&mut self, a0: CastCx) -> CastResult {
        (self.kits.batrider.cast_flamebreak)(self, a0)
    }
    #[inline]
    pub fn cast_flaming_lasso(&mut self, a0: CastCx) -> CastResult {
        (self.kits.batrider.cast_flaming_lasso)(self, a0)
    }
    #[inline]
    pub fn cast_sticky_napalm(&mut self, a0: CastCx) -> CastResult {
        (self.kits.batrider.cast_sticky_napalm)(self, a0)
    }
    #[inline]
    pub fn constrain_lasso_positions(&mut self) {
        (self.kits.batrider.constrain_lasso_positions)(self)
    }
    #[inline]
    pub fn explode_flamebreak(&mut self, a0: Entity, a1: Team, a2: Vec2, a3: usize) {
        (self.kits.batrider.explode_flamebreak)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn on_attack_landed_batrider(&mut self, a0: Entity, a1: Entity, a2: &Landed) {
        (self.kits.batrider.on_attack_landed_batrider)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_damage_batrider(&mut self, a0: &[Landed]) {
        (self.kits.batrider.on_damage_batrider)(self, a0)
    }
    #[inline]
    pub fn release_lasso(&mut self, a0: FlamingLasso) {
        (self.kits.batrider.release_lasso)(self, a0)
    }
    #[inline]
    pub fn teardown_batrider(&mut self, a0: Entity, a1: bool) {
        (self.kits.batrider.teardown_batrider)(self, a0, a1)
    }
    #[inline]
    pub fn tick_batrider(&mut self) {
        (self.kits.batrider.tick_batrider)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_firefly: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `batrider::cast_firefly` invoked with stub KitCalls")
    },
    cast_flamebreak: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `batrider::cast_flamebreak` invoked with stub KitCalls")
    },
    cast_flaming_lasso: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `batrider::cast_flaming_lasso` invoked with stub KitCalls")
    },
    cast_sticky_napalm: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `batrider::cast_sticky_napalm` invoked with stub KitCalls")
    },
    constrain_lasso_positions: |_: &mut World| {
        panic!("kit call `batrider::constrain_lasso_positions` invoked with stub KitCalls")
    },
    explode_flamebreak: |_: &mut World, _: Entity, _: Team, _: Vec2, _: usize| {
        panic!("kit call `batrider::explode_flamebreak` invoked with stub KitCalls")
    },
    on_attack_landed_batrider: |_: &mut World, _: Entity, _: Entity, _: &Landed| {
        panic!("kit call `batrider::on_attack_landed_batrider` invoked with stub KitCalls")
    },
    on_damage_batrider: |_: &mut World, _: &[Landed]| {
        panic!("kit call `batrider::on_damage_batrider` invoked with stub KitCalls")
    },
    release_lasso: |_: &mut World, _: FlamingLasso| {
        panic!("kit call `batrider::release_lasso` invoked with stub KitCalls")
    },
    teardown_batrider: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `batrider::teardown_batrider` invoked with stub KitCalls")
    },
    tick_batrider: |_: &mut World| {
        panic!("kit call `batrider::tick_batrider` invoked with stub KitCalls")
    },
};
