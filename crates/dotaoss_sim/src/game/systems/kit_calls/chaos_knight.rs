//! Generated `KitCalls` table and forwarders for `chaos_knight`.

use crate::engine::Entity;
use crate::game::systems::strike::Boost;
use crate::game::{CastCx, CastResult, Landed, TrackingProjectile, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub apply_chaos_strike: fn(&mut World, Entity, Entity, &mut Boost),
    pub cast_armageddon: fn(&mut World, CastCx) -> CastResult,
    pub cast_armageddon_end: fn(&mut World, CastCx) -> CastResult,
    pub cast_chaos_bolt: fn(&mut World, CastCx) -> CastResult,
    pub cast_phantasm: fn(&mut World, CastCx) -> CastResult,
    pub cast_reality_rift: fn(&mut World, CastCx) -> CastResult,
    pub chaos_bolt_impact: fn(&mut World, TrackingProjectile),
    pub lose_armageddon_speed: fn(&mut World, Entity),
    pub on_chaos_strike_landed: fn(&mut World, Entity, Entity, &Landed),
    pub stop_armageddon_order: fn(&mut World, Entity),
    pub tick_chaos_knight: fn(&mut World),
}

impl World {
    #[inline]
    pub fn apply_chaos_strike(&mut self, a0: Entity, a1: Entity, a2: &mut Boost) {
        (self.kits.chaos_knight.apply_chaos_strike)(self, a0, a1, a2)
    }
    #[inline]
    pub fn cast_armageddon(&mut self, a0: CastCx) -> CastResult {
        (self.kits.chaos_knight.cast_armageddon)(self, a0)
    }
    #[inline]
    pub fn cast_armageddon_end(&mut self, a0: CastCx) -> CastResult {
        (self.kits.chaos_knight.cast_armageddon_end)(self, a0)
    }
    #[inline]
    pub fn cast_chaos_bolt(&mut self, a0: CastCx) -> CastResult {
        (self.kits.chaos_knight.cast_chaos_bolt)(self, a0)
    }
    #[inline]
    pub fn cast_phantasm(&mut self, a0: CastCx) -> CastResult {
        (self.kits.chaos_knight.cast_phantasm)(self, a0)
    }
    #[inline]
    pub fn cast_reality_rift(&mut self, a0: CastCx) -> CastResult {
        (self.kits.chaos_knight.cast_reality_rift)(self, a0)
    }
    #[inline]
    pub fn chaos_bolt_impact(&mut self, a0: TrackingProjectile) {
        (self.kits.chaos_knight.chaos_bolt_impact)(self, a0)
    }
    #[inline]
    pub fn lose_armageddon_speed(&mut self, a0: Entity) {
        (self.kits.chaos_knight.lose_armageddon_speed)(self, a0)
    }
    #[inline]
    pub fn on_chaos_strike_landed(&mut self, a0: Entity, a1: Entity, a2: &Landed) {
        (self.kits.chaos_knight.on_chaos_strike_landed)(self, a0, a1, a2)
    }
    #[inline]
    pub fn stop_armageddon_order(&mut self, a0: Entity) {
        (self.kits.chaos_knight.stop_armageddon_order)(self, a0)
    }
    #[inline]
    pub fn tick_chaos_knight(&mut self) {
        (self.kits.chaos_knight.tick_chaos_knight)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    apply_chaos_strike: |_: &mut World, _: Entity, _: Entity, _: &mut Boost| {
        panic!("kit call `chaos_knight::apply_chaos_strike` invoked with stub KitCalls")
    },
    cast_armageddon: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `chaos_knight::cast_armageddon` invoked with stub KitCalls")
    },
    cast_armageddon_end: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `chaos_knight::cast_armageddon_end` invoked with stub KitCalls")
    },
    cast_chaos_bolt: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `chaos_knight::cast_chaos_bolt` invoked with stub KitCalls")
    },
    cast_phantasm: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `chaos_knight::cast_phantasm` invoked with stub KitCalls")
    },
    cast_reality_rift: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `chaos_knight::cast_reality_rift` invoked with stub KitCalls")
    },
    chaos_bolt_impact: |_: &mut World, _: TrackingProjectile| {
        panic!("kit call `chaos_knight::chaos_bolt_impact` invoked with stub KitCalls")
    },
    lose_armageddon_speed: |_: &mut World, _: Entity| {
        panic!("kit call `chaos_knight::lose_armageddon_speed` invoked with stub KitCalls")
    },
    on_chaos_strike_landed: |_: &mut World, _: Entity, _: Entity, _: &Landed| {
        panic!("kit call `chaos_knight::on_chaos_strike_landed` invoked with stub KitCalls")
    },
    stop_armageddon_order: |_: &mut World, _: Entity| {
        panic!("kit call `chaos_knight::stop_armageddon_order` invoked with stub KitCalls")
    },
    tick_chaos_knight: |_: &mut World| {
        panic!("kit call `chaos_knight::tick_chaos_knight` invoked with stub KitCalls")
    },
};
