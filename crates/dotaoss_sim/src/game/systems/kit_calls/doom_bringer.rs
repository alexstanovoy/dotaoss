//! Generated `KitCalls` table and forwarders for `doom_bringer`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, HitEffect, Landed, RemovalReason, World};
use dotaoss_core::Lv;
use dotaoss_proto::Inflictor;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_devour: fn(&mut World, CastCx) -> CastResult,
    pub cast_doom: fn(&mut World, CastCx) -> CastResult,
    pub cast_infernal_blade: fn(&mut World, CastCx) -> CastResult,
    pub cast_scorched_earth: fn(&mut World, CastCx) -> CastResult,
    pub devour_shard_bonus: fn(&World, Entity, Option<Inflictor>, &Lv) -> i32,
    pub finish_lvl_pain_curse: fn(&mut World, Entity, Entity, RemovalReason),
    pub maybe_consume_infernal_blade: fn(&mut World, Entity, Entity) -> HitEffect,
    pub on_attack_landed_doom: fn(&mut World, Entity, Entity, HitEffect),
    pub record_lvl_pain_damage: fn(&mut World, &[Landed]),
    pub teardown_doom_bringer: fn(&mut World, Entity, bool),
    pub tick_doom_bringer: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_devour(&mut self, a0: CastCx) -> CastResult {
        (self.kits.doom_bringer.cast_devour)(self, a0)
    }
    #[inline]
    pub fn cast_doom(&mut self, a0: CastCx) -> CastResult {
        (self.kits.doom_bringer.cast_doom)(self, a0)
    }
    #[inline]
    pub fn cast_infernal_blade(&mut self, a0: CastCx) -> CastResult {
        (self.kits.doom_bringer.cast_infernal_blade)(self, a0)
    }
    #[inline]
    pub fn cast_scorched_earth(&mut self, a0: CastCx) -> CastResult {
        (self.kits.doom_bringer.cast_scorched_earth)(self, a0)
    }
    #[inline]
    pub fn devour_shard_bonus(&self, a0: Entity, a1: Option<Inflictor>, a2: &Lv) -> i32 {
        (self.kits.doom_bringer.devour_shard_bonus)(self, a0, a1, a2)
    }
    #[inline]
    pub fn finish_lvl_pain_curse(&mut self, a0: Entity, a1: Entity, a2: RemovalReason) {
        (self.kits.doom_bringer.finish_lvl_pain_curse)(self, a0, a1, a2)
    }
    #[inline]
    pub fn maybe_consume_infernal_blade(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.doom_bringer.maybe_consume_infernal_blade)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_doom(&mut self, a0: Entity, a1: Entity, a2: HitEffect) {
        (self.kits.doom_bringer.on_attack_landed_doom)(self, a0, a1, a2)
    }
    #[inline]
    pub fn record_lvl_pain_damage(&mut self, a0: &[Landed]) {
        (self.kits.doom_bringer.record_lvl_pain_damage)(self, a0)
    }
    #[inline]
    pub fn teardown_doom_bringer(&mut self, a0: Entity, a1: bool) {
        (self.kits.doom_bringer.teardown_doom_bringer)(self, a0, a1)
    }
    #[inline]
    pub fn tick_doom_bringer(&mut self) {
        (self.kits.doom_bringer.tick_doom_bringer)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_devour: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `doom_bringer::cast_devour` invoked with stub KitCalls")
    },
    cast_doom: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `doom_bringer::cast_doom` invoked with stub KitCalls")
    },
    cast_infernal_blade: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `doom_bringer::cast_infernal_blade` invoked with stub KitCalls")
    },
    cast_scorched_earth: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `doom_bringer::cast_scorched_earth` invoked with stub KitCalls")
    },
    devour_shard_bonus: |_: &World, _: Entity, _: Option<Inflictor>, _: &Lv| -> i32 {
        panic!("kit call `doom_bringer::devour_shard_bonus` invoked with stub KitCalls")
    },
    finish_lvl_pain_curse: |_: &mut World, _: Entity, _: Entity, _: RemovalReason| {
        panic!("kit call `doom_bringer::finish_lvl_pain_curse` invoked with stub KitCalls")
    },
    maybe_consume_infernal_blade: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!("kit call `doom_bringer::maybe_consume_infernal_blade` invoked with stub KitCalls")
    },
    on_attack_landed_doom: |_: &mut World, _: Entity, _: Entity, _: HitEffect| {
        panic!("kit call `doom_bringer::on_attack_landed_doom` invoked with stub KitCalls")
    },
    record_lvl_pain_damage: |_: &mut World, _: &[Landed]| {
        panic!("kit call `doom_bringer::record_lvl_pain_damage` invoked with stub KitCalls")
    },
    teardown_doom_bringer: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `doom_bringer::teardown_doom_bringer` invoked with stub KitCalls")
    },
    tick_doom_bringer: |_: &mut World| {
        panic!("kit call `doom_bringer::tick_doom_bringer` invoked with stub KitCalls")
    },
};
