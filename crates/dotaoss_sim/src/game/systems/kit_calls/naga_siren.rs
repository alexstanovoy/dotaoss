//! Generated `KitCalls` table and forwarders for `naga_siren`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Modifier, World};
use dotaoss_proto::Target;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_ensnare: fn(&mut World, CastCx) -> CastResult,
    pub cast_mirror_image: fn(&mut World, CastCx) -> CastResult,
    pub cast_song_of_the_siren: fn(&mut World, CastCx) -> CastResult,
    pub cast_song_of_the_siren_cancel: fn(&mut World, CastCx) -> CastResult,
    pub clear_naga_siren_state: fn(&mut World, Entity, bool),
    pub illusion_family: fn(&World, Entity) -> Vec<Entity>,
    pub on_attack_landed_naga_siren: fn(&mut World, Entity, Entity),
    pub on_ensnare_impact: fn(&mut World, Entity, Entity, dotaoss_core::DeltaModifier, u32),
    pub reel_in_begins: fn(&mut World, CastCx) -> CastResult,
    pub reel_in_ends: fn(&mut World, Entity, Target),
    pub reel_in_holds: fn(&mut World, Entity, Target) -> bool,
    pub tick_naga_siren: fn(&mut World),
    pub tick_song: fn(&mut World, Entity, &Modifier, usize),
}

impl World {
    #[inline]
    pub fn cast_ensnare(&mut self, a0: CastCx) -> CastResult {
        (self.kits.naga_siren.cast_ensnare)(self, a0)
    }
    #[inline]
    pub fn cast_mirror_image(&mut self, a0: CastCx) -> CastResult {
        (self.kits.naga_siren.cast_mirror_image)(self, a0)
    }
    #[inline]
    pub fn cast_song_of_the_siren(&mut self, a0: CastCx) -> CastResult {
        (self.kits.naga_siren.cast_song_of_the_siren)(self, a0)
    }
    #[inline]
    pub fn cast_song_of_the_siren_cancel(&mut self, a0: CastCx) -> CastResult {
        (self.kits.naga_siren.cast_song_of_the_siren_cancel)(self, a0)
    }
    #[inline]
    pub fn clear_naga_siren_state(&mut self, a0: Entity, a1: bool) {
        (self.kits.naga_siren.clear_naga_siren_state)(self, a0, a1)
    }
    #[inline]
    pub fn illusion_family(&self, a0: Entity) -> Vec<Entity> {
        (self.kits.naga_siren.illusion_family)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_naga_siren(&mut self, a0: Entity, a1: Entity) {
        (self.kits.naga_siren.on_attack_landed_naga_siren)(self, a0, a1)
    }
    #[inline]
    pub fn on_ensnare_impact(
        &mut self,
        a0: Entity,
        a1: Entity,
        a2: dotaoss_core::DeltaModifier,
        a3: u32,
    ) {
        (self.kits.naga_siren.on_ensnare_impact)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn reel_in_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.naga_siren.reel_in_begins)(self, a0)
    }
    #[inline]
    pub fn reel_in_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.naga_siren.reel_in_ends)(self, a0, a1)
    }
    #[inline]
    pub fn reel_in_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.naga_siren.reel_in_holds)(self, a0, a1)
    }
    #[inline]
    pub fn tick_naga_siren(&mut self) {
        (self.kits.naga_siren.tick_naga_siren)(self)
    }
    #[inline]
    pub fn tick_song(&mut self, a0: Entity, a1: &Modifier, a2: usize) {
        (self.kits.naga_siren.tick_song)(self, a0, a1, a2)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_ensnare: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `naga_siren::cast_ensnare` invoked with stub KitCalls")
    },
    cast_mirror_image: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `naga_siren::cast_mirror_image` invoked with stub KitCalls")
    },
    cast_song_of_the_siren: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `naga_siren::cast_song_of_the_siren` invoked with stub KitCalls")
    },
    cast_song_of_the_siren_cancel: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `naga_siren::cast_song_of_the_siren_cancel` invoked with stub KitCalls")
    },
    clear_naga_siren_state: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `naga_siren::clear_naga_siren_state` invoked with stub KitCalls")
    },
    illusion_family: |_: &World, _: Entity| -> Vec<Entity> {
        panic!("kit call `naga_siren::illusion_family` invoked with stub KitCalls")
    },
    on_attack_landed_naga_siren: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `naga_siren::on_attack_landed_naga_siren` invoked with stub KitCalls")
    },
    on_ensnare_impact: |_: &mut World,
                        _: Entity,
                        _: Entity,
                        _: dotaoss_core::DeltaModifier,
                        _: u32| {
        panic!("kit call `naga_siren::on_ensnare_impact` invoked with stub KitCalls")
    },
    reel_in_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `naga_siren::reel_in_begins` invoked with stub KitCalls")
    },
    reel_in_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `naga_siren::reel_in_ends` invoked with stub KitCalls")
    },
    reel_in_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `naga_siren::reel_in_holds` invoked with stub KitCalls")
    },
    tick_naga_siren: |_: &mut World| {
        panic!("kit call `naga_siren::tick_naga_siren` invoked with stub KitCalls")
    },
    tick_song: |_: &mut World, _: Entity, _: &Modifier, _: usize| {
        panic!("kit call `naga_siren::tick_song` invoked with stub KitCalls")
    },
};
