//! Generated `KitCalls` table and forwarders for `morphling`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, StatOverlay, World};
use dotaoss_proto::{AbilityId as Ab, Target};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_adaptive_strike: fn(&mut World, CastCx) -> CastResult,
    pub cast_morph: fn(&mut World, CastCx) -> CastResult,
    pub cast_morph_replicate: fn(&mut World, CastCx) -> CastResult,
    pub cast_shift_agility: fn(&mut World, CastCx) -> CastResult,
    pub cast_shift_strength: fn(&mut World, CastCx) -> CastResult,
    pub cast_waveform: fn(&mut World, CastCx) -> CastResult,
    pub gather_ebb_and_flow: fn(&mut World, Option<&[Entity]>, &mut Vec<(Entity, StatOverlay)>),
    pub queue_morph_echoes: fn(&mut World, Entity, usize, Ab, Target),
}

impl World {
    #[inline]
    pub fn cast_adaptive_strike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.morphling.cast_adaptive_strike)(self, a0)
    }
    #[inline]
    pub fn cast_morph(&mut self, a0: CastCx) -> CastResult {
        (self.kits.morphling.cast_morph)(self, a0)
    }
    #[inline]
    pub fn cast_morph_replicate(&mut self, a0: CastCx) -> CastResult {
        (self.kits.morphling.cast_morph_replicate)(self, a0)
    }
    #[inline]
    pub fn cast_shift_agility(&mut self, a0: CastCx) -> CastResult {
        (self.kits.morphling.cast_shift_agility)(self, a0)
    }
    #[inline]
    pub fn cast_shift_strength(&mut self, a0: CastCx) -> CastResult {
        (self.kits.morphling.cast_shift_strength)(self, a0)
    }
    #[inline]
    pub fn cast_waveform(&mut self, a0: CastCx) -> CastResult {
        (self.kits.morphling.cast_waveform)(self, a0)
    }
    #[inline]
    pub fn gather_ebb_and_flow(
        &mut self,
        a0: Option<&[Entity]>,
        a1: &mut Vec<(Entity, StatOverlay)>,
    ) {
        (self.kits.morphling.gather_ebb_and_flow)(self, a0, a1)
    }
    #[inline]
    pub fn queue_morph_echoes(&mut self, a0: Entity, a1: usize, a2: Ab, a3: Target) {
        (self.kits.morphling.queue_morph_echoes)(self, a0, a1, a2, a3)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_adaptive_strike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `morphling::cast_adaptive_strike` invoked with stub KitCalls")
    },
    cast_morph: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `morphling::cast_morph` invoked with stub KitCalls")
    },
    cast_morph_replicate: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `morphling::cast_morph_replicate` invoked with stub KitCalls")
    },
    cast_shift_agility: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `morphling::cast_shift_agility` invoked with stub KitCalls")
    },
    cast_shift_strength: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `morphling::cast_shift_strength` invoked with stub KitCalls")
    },
    cast_waveform: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `morphling::cast_waveform` invoked with stub KitCalls")
    },
    gather_ebb_and_flow: |_: &mut World,
                          _: Option<&[Entity]>,
                          _: &mut Vec<(Entity, StatOverlay)>| {
        panic!("kit call `morphling::gather_ebb_and_flow` invoked with stub KitCalls")
    },
    queue_morph_echoes: |_: &mut World, _: Entity, _: usize, _: Ab, _: Target| {
        panic!("kit call `morphling::queue_morph_echoes` invoked with stub KitCalls")
    },
};
