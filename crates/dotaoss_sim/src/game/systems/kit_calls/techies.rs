//! Generated `KitCalls` table and forwarders for `techies`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, MadBarrel, RemovalReason, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_blast_off: fn(&mut World, CastCx) -> CastResult,
    pub cast_focused_detonate: fn(&mut World, CastCx) -> CastResult,
    pub cast_minefield_sign: fn(&mut World, CastCx) -> CastResult,
    pub cast_mutually_assured_destruction: fn(&mut World, CastCx) -> CastResult,
    pub cast_proximity_mines: fn(&mut World, CastCx) -> CastResult,
    pub cast_reactive_tazer: fn(&mut World, CastCx) -> CastResult,
    pub cast_reactive_tazer_stop: fn(&mut World, CastCx) -> CastResult,
    pub cast_sticky_bomb: fn(&mut World, CastCx) -> CastResult,
    pub land_mad_barrel: fn(&mut World, MadBarrel),
    pub on_attack_landed_techies: fn(&mut World, Entity, Entity),
    pub on_death_techies: fn(&mut World, Entity),
    pub reactive_tazer_removed: fn(&mut World, Entity, Entity, RemovalReason),
    pub teardown_techies: fn(&mut World, Entity, bool),
    pub tick_techies: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_blast_off(&mut self, a0: CastCx) -> CastResult {
        (self.kits.techies.cast_blast_off)(self, a0)
    }
    #[inline]
    pub fn cast_focused_detonate(&mut self, a0: CastCx) -> CastResult {
        (self.kits.techies.cast_focused_detonate)(self, a0)
    }
    #[inline]
    pub fn cast_minefield_sign(&mut self, a0: CastCx) -> CastResult {
        (self.kits.techies.cast_minefield_sign)(self, a0)
    }
    #[inline]
    pub fn cast_mutually_assured_destruction(&mut self, a0: CastCx) -> CastResult {
        (self.kits.techies.cast_mutually_assured_destruction)(self, a0)
    }
    #[inline]
    pub fn cast_proximity_mines(&mut self, a0: CastCx) -> CastResult {
        (self.kits.techies.cast_proximity_mines)(self, a0)
    }
    #[inline]
    pub fn cast_reactive_tazer(&mut self, a0: CastCx) -> CastResult {
        (self.kits.techies.cast_reactive_tazer)(self, a0)
    }
    #[inline]
    pub fn cast_reactive_tazer_stop(&mut self, a0: CastCx) -> CastResult {
        (self.kits.techies.cast_reactive_tazer_stop)(self, a0)
    }
    #[inline]
    pub fn cast_sticky_bomb(&mut self, a0: CastCx) -> CastResult {
        (self.kits.techies.cast_sticky_bomb)(self, a0)
    }
    #[inline]
    pub fn land_mad_barrel(&mut self, a0: MadBarrel) {
        (self.kits.techies.land_mad_barrel)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_techies(&mut self, a0: Entity, a1: Entity) {
        (self.kits.techies.on_attack_landed_techies)(self, a0, a1)
    }
    #[inline]
    pub fn on_death_techies(&mut self, a0: Entity) {
        (self.kits.techies.on_death_techies)(self, a0)
    }
    #[inline]
    pub fn reactive_tazer_removed(&mut self, a0: Entity, a1: Entity, a2: RemovalReason) {
        (self.kits.techies.reactive_tazer_removed)(self, a0, a1, a2)
    }
    #[inline]
    pub fn teardown_techies(&mut self, a0: Entity, a1: bool) {
        (self.kits.techies.teardown_techies)(self, a0, a1)
    }
    #[inline]
    pub fn tick_techies(&mut self) {
        (self.kits.techies.tick_techies)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_blast_off: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `techies::cast_blast_off` invoked with stub KitCalls")
    },
    cast_focused_detonate: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `techies::cast_focused_detonate` invoked with stub KitCalls")
    },
    cast_minefield_sign: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `techies::cast_minefield_sign` invoked with stub KitCalls")
    },
    cast_mutually_assured_destruction: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `techies::cast_mutually_assured_destruction` invoked with stub KitCalls")
    },
    cast_proximity_mines: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `techies::cast_proximity_mines` invoked with stub KitCalls")
    },
    cast_reactive_tazer: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `techies::cast_reactive_tazer` invoked with stub KitCalls")
    },
    cast_reactive_tazer_stop: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `techies::cast_reactive_tazer_stop` invoked with stub KitCalls")
    },
    cast_sticky_bomb: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `techies::cast_sticky_bomb` invoked with stub KitCalls")
    },
    land_mad_barrel: |_: &mut World, _: MadBarrel| {
        panic!("kit call `techies::land_mad_barrel` invoked with stub KitCalls")
    },
    on_attack_landed_techies: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `techies::on_attack_landed_techies` invoked with stub KitCalls")
    },
    on_death_techies: |_: &mut World, _: Entity| {
        panic!("kit call `techies::on_death_techies` invoked with stub KitCalls")
    },
    reactive_tazer_removed: |_: &mut World, _: Entity, _: Entity, _: RemovalReason| {
        panic!("kit call `techies::reactive_tazer_removed` invoked with stub KitCalls")
    },
    teardown_techies: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `techies::teardown_techies` invoked with stub KitCalls")
    },
    tick_techies: |_: &mut World| {
        panic!("kit call `techies::tick_techies` invoked with stub KitCalls")
    },
};
