//! Generated `KitCalls` table and forwarders for `dazzle`.

use crate::game::{CastCx, CastResult, Entity, Modifier, World};
use dotaoss_proto::ItemId;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_nothl_projection: fn(&mut World, CastCx) -> CastResult,
    pub cast_nothl_projection_end: fn(&mut World, CastCx) -> CastResult,
    pub cast_poison_touch: fn(&mut World, CastCx) -> CastResult,
    pub cast_shadow_wave: fn(&mut World, CastCx) -> CastResult,
    pub cast_shallow_grave: fn(&mut World, CastCx) -> CastResult,
    pub cast_through_the_realm: fn(&mut World, CastCx) -> CastResult,
    pub note_nothl_charges: fn(&mut World, Entity, ItemId, i16),
    pub on_attack_landed_poison_touch: fn(&mut World, Entity, Entity),
    pub on_dazzle_poison_touch_impact: fn(&mut World, Entity, Entity),
    pub on_shallow_grave_expired: fn(&mut World, Entity, &Modifier),
    pub poison_touch_past_block: fn(&mut World, CastCx),
    pub refresh_shallow_grave_amp: fn(&mut World, Entity),
    pub teardown_dazzle: fn(&mut World, Entity, bool),
    pub tick_dazzle: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_nothl_projection(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dazzle.cast_nothl_projection)(self, a0)
    }
    #[inline]
    pub fn cast_nothl_projection_end(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dazzle.cast_nothl_projection_end)(self, a0)
    }
    #[inline]
    pub fn cast_poison_touch(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dazzle.cast_poison_touch)(self, a0)
    }
    #[inline]
    pub fn cast_shadow_wave(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dazzle.cast_shadow_wave)(self, a0)
    }
    #[inline]
    pub fn cast_shallow_grave(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dazzle.cast_shallow_grave)(self, a0)
    }
    #[inline]
    pub fn cast_through_the_realm(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dazzle.cast_through_the_realm)(self, a0)
    }
    #[inline]
    pub fn note_nothl_charges(&mut self, a0: Entity, a1: ItemId, a2: i16) {
        (self.kits.dazzle.note_nothl_charges)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_attack_landed_poison_touch(&mut self, a0: Entity, a1: Entity) {
        (self.kits.dazzle.on_attack_landed_poison_touch)(self, a0, a1)
    }
    #[inline]
    pub fn on_dazzle_poison_touch_impact(&mut self, a0: Entity, a1: Entity) {
        (self.kits.dazzle.on_dazzle_poison_touch_impact)(self, a0, a1)
    }
    #[inline]
    pub fn on_shallow_grave_expired(&mut self, a0: Entity, a1: &Modifier) {
        (self.kits.dazzle.on_shallow_grave_expired)(self, a0, a1)
    }
    #[inline]
    pub fn poison_touch_past_block(&mut self, a0: CastCx) {
        (self.kits.dazzle.poison_touch_past_block)(self, a0)
    }
    #[inline]
    pub fn refresh_shallow_grave_amp(&mut self, a0: Entity) {
        (self.kits.dazzle.refresh_shallow_grave_amp)(self, a0)
    }
    #[inline]
    pub fn teardown_dazzle(&mut self, a0: Entity, a1: bool) {
        (self.kits.dazzle.teardown_dazzle)(self, a0, a1)
    }
    #[inline]
    pub fn tick_dazzle(&mut self) {
        (self.kits.dazzle.tick_dazzle)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_nothl_projection: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dazzle::cast_nothl_projection` invoked with stub KitCalls")
    },
    cast_nothl_projection_end: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dazzle::cast_nothl_projection_end` invoked with stub KitCalls")
    },
    cast_poison_touch: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dazzle::cast_poison_touch` invoked with stub KitCalls")
    },
    cast_shadow_wave: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dazzle::cast_shadow_wave` invoked with stub KitCalls")
    },
    cast_shallow_grave: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dazzle::cast_shallow_grave` invoked with stub KitCalls")
    },
    cast_through_the_realm: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dazzle::cast_through_the_realm` invoked with stub KitCalls")
    },
    note_nothl_charges: |_: &mut World, _: Entity, _: ItemId, _: i16| {
        panic!("kit call `dazzle::note_nothl_charges` invoked with stub KitCalls")
    },
    on_attack_landed_poison_touch: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `dazzle::on_attack_landed_poison_touch` invoked with stub KitCalls")
    },
    on_dazzle_poison_touch_impact: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `dazzle::on_dazzle_poison_touch_impact` invoked with stub KitCalls")
    },
    on_shallow_grave_expired: |_: &mut World, _: Entity, _: &Modifier| {
        panic!("kit call `dazzle::on_shallow_grave_expired` invoked with stub KitCalls")
    },
    poison_touch_past_block: |_: &mut World, _: CastCx| {
        panic!("kit call `dazzle::poison_touch_past_block` invoked with stub KitCalls")
    },
    refresh_shallow_grave_amp: |_: &mut World, _: Entity| {
        panic!("kit call `dazzle::refresh_shallow_grave_amp` invoked with stub KitCalls")
    },
    teardown_dazzle: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `dazzle::teardown_dazzle` invoked with stub KitCalls")
    },
    tick_dazzle: |_: &mut World| {
        panic!("kit call `dazzle::tick_dazzle` invoked with stub KitCalls")
    },
};
