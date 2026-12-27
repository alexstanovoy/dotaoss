//! Generated `KitCalls` table and forwarders for `dragon_knight`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_breathe_fire: fn(&mut World, CastCx) -> CastResult,
    pub cast_dragon_tail: fn(&mut World, CastCx) -> CastResult,
    pub cast_elder_dragon_form: fn(&mut World, CastCx) -> CastResult,
    pub cast_fireball: fn(&mut World, CastCx) -> CastResult,
    pub elder_dragon_form_rank: fn(&World, Entity) -> usize,
    pub on_attack_landed_dragon_knight: fn(&mut World, Entity, Entity, &Landed),
}

impl World {
    #[inline]
    pub fn cast_breathe_fire(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dragon_knight.cast_breathe_fire)(self, a0)
    }
    #[inline]
    pub fn cast_dragon_tail(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dragon_knight.cast_dragon_tail)(self, a0)
    }
    #[inline]
    pub fn cast_elder_dragon_form(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dragon_knight.cast_elder_dragon_form)(self, a0)
    }
    #[inline]
    pub fn cast_fireball(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dragon_knight.cast_fireball)(self, a0)
    }
    #[inline]
    pub fn elder_dragon_form_rank(&self, a0: Entity) -> usize {
        (self.kits.dragon_knight.elder_dragon_form_rank)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_dragon_knight(&mut self, a0: Entity, a1: Entity, a2: &Landed) {
        (self.kits.dragon_knight.on_attack_landed_dragon_knight)(self, a0, a1, a2)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_breathe_fire: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dragon_knight::cast_breathe_fire` invoked with stub KitCalls")
    },
    cast_dragon_tail: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dragon_knight::cast_dragon_tail` invoked with stub KitCalls")
    },
    cast_elder_dragon_form: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dragon_knight::cast_elder_dragon_form` invoked with stub KitCalls")
    },
    cast_fireball: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dragon_knight::cast_fireball` invoked with stub KitCalls")
    },
    elder_dragon_form_rank: |_: &World, _: Entity| -> usize {
        panic!("kit call `dragon_knight::elder_dragon_form_rank` invoked with stub KitCalls")
    },
    on_attack_landed_dragon_knight: |_: &mut World, _: Entity, _: Entity, _: &Landed| {
        panic!(
            "kit call `dragon_knight::on_attack_landed_dragon_knight` invoked with stub KitCalls"
        )
    },
};
