//! Generated `KitCalls` table and forwarders for `alchemist`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, TrackingProjectile, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub apply_corrosive_weaponry: fn(&mut World, Entity, Entity, dotaoss_core::DeltaModifier, u32),
    pub berserk_potion_impact: fn(&mut World, TrackingProjectile),
    pub cast_acid_spray: fn(&mut World, CastCx) -> CastResult,
    pub cast_berserk_potion: fn(&mut World, CastCx) -> CastResult,
    pub cast_chemical_rage: fn(&mut World, CastCx) -> CastResult,
    pub cast_unstable_concoction: fn(&mut World, CastCx) -> CastResult,
    pub cast_unstable_concoction_throw: fn(&mut World, CastCx) -> CastResult,
    pub is_brewing_concoction: fn(&World, Entity) -> bool,
    pub on_attack_landed_alchemist: fn(&mut World, Entity, Entity),
    pub on_kill_goblins_greed: fn(&mut World, Entity, Entity),
    pub pay_goblins_greed_bounty_rune: fn(&mut World, dotaoss_proto::Team, i32),
    pub teardown_alchemist: fn(&mut World, Entity, bool),
    pub tick_alchemist: fn(&mut World),
    pub try_gift_scepter: fn(&mut World, Entity, usize, Target) -> bool,
}

impl World {
    #[inline]
    pub fn apply_corrosive_weaponry(
        &mut self,
        a0: Entity,
        a1: Entity,
        a2: dotaoss_core::DeltaModifier,
        a3: u32,
    ) {
        (self.kits.alchemist.apply_corrosive_weaponry)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn berserk_potion_impact(&mut self, a0: TrackingProjectile) {
        (self.kits.alchemist.berserk_potion_impact)(self, a0)
    }
    #[inline]
    pub fn cast_acid_spray(&mut self, a0: CastCx) -> CastResult {
        (self.kits.alchemist.cast_acid_spray)(self, a0)
    }
    #[inline]
    pub fn cast_berserk_potion(&mut self, a0: CastCx) -> CastResult {
        (self.kits.alchemist.cast_berserk_potion)(self, a0)
    }
    #[inline]
    pub fn cast_chemical_rage(&mut self, a0: CastCx) -> CastResult {
        (self.kits.alchemist.cast_chemical_rage)(self, a0)
    }
    #[inline]
    pub fn cast_unstable_concoction(&mut self, a0: CastCx) -> CastResult {
        (self.kits.alchemist.cast_unstable_concoction)(self, a0)
    }
    #[inline]
    pub fn cast_unstable_concoction_throw(&mut self, a0: CastCx) -> CastResult {
        (self.kits.alchemist.cast_unstable_concoction_throw)(self, a0)
    }
    #[inline]
    pub fn is_brewing_concoction(&self, a0: Entity) -> bool {
        (self.kits.alchemist.is_brewing_concoction)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_alchemist(&mut self, a0: Entity, a1: Entity) {
        (self.kits.alchemist.on_attack_landed_alchemist)(self, a0, a1)
    }
    #[inline]
    pub fn on_kill_goblins_greed(&mut self, a0: Entity, a1: Entity) {
        (self.kits.alchemist.on_kill_goblins_greed)(self, a0, a1)
    }
    #[inline]
    pub fn pay_goblins_greed_bounty_rune(&mut self, a0: dotaoss_proto::Team, a1: i32) {
        (self.kits.alchemist.pay_goblins_greed_bounty_rune)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_alchemist(&mut self, a0: Entity, a1: bool) {
        (self.kits.alchemist.teardown_alchemist)(self, a0, a1)
    }
    #[inline]
    pub fn tick_alchemist(&mut self) {
        (self.kits.alchemist.tick_alchemist)(self)
    }
    #[inline]
    pub fn try_gift_scepter(&mut self, a0: Entity, a1: usize, a2: Target) -> bool {
        (self.kits.alchemist.try_gift_scepter)(self, a0, a1, a2)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    apply_corrosive_weaponry: |_: &mut World,
                               _: Entity,
                               _: Entity,
                               _: dotaoss_core::DeltaModifier,
                               _: u32| {
        panic!("kit call `alchemist::apply_corrosive_weaponry` invoked with stub KitCalls")
    },
    berserk_potion_impact: |_: &mut World, _: TrackingProjectile| {
        panic!("kit call `alchemist::berserk_potion_impact` invoked with stub KitCalls")
    },
    cast_acid_spray: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `alchemist::cast_acid_spray` invoked with stub KitCalls")
    },
    cast_berserk_potion: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `alchemist::cast_berserk_potion` invoked with stub KitCalls")
    },
    cast_chemical_rage: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `alchemist::cast_chemical_rage` invoked with stub KitCalls")
    },
    cast_unstable_concoction: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `alchemist::cast_unstable_concoction` invoked with stub KitCalls")
    },
    cast_unstable_concoction_throw: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `alchemist::cast_unstable_concoction_throw` invoked with stub KitCalls")
    },
    is_brewing_concoction: |_: &World, _: Entity| -> bool {
        panic!("kit call `alchemist::is_brewing_concoction` invoked with stub KitCalls")
    },
    on_attack_landed_alchemist: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `alchemist::on_attack_landed_alchemist` invoked with stub KitCalls")
    },
    on_kill_goblins_greed: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `alchemist::on_kill_goblins_greed` invoked with stub KitCalls")
    },
    pay_goblins_greed_bounty_rune: |_: &mut World, _: dotaoss_proto::Team, _: i32| {
        panic!("kit call `alchemist::pay_goblins_greed_bounty_rune` invoked with stub KitCalls")
    },
    teardown_alchemist: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `alchemist::teardown_alchemist` invoked with stub KitCalls")
    },
    tick_alchemist: |_: &mut World| {
        panic!("kit call `alchemist::tick_alchemist` invoked with stub KitCalls")
    },
    try_gift_scepter: |_: &mut World, _: Entity, _: usize, _: Target| -> bool {
        panic!("kit call `alchemist::try_gift_scepter` invoked with stub KitCalls")
    },
};
