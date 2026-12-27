//! Generated `KitCalls` table and forwarders for `largo`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, World};
use dotaoss_proto::{AbilityId, Target};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_catchy_lick: fn(&mut World, CastCx) -> CastResult,
    pub cast_croak_of_genius: fn(&mut World, CastCx) -> CastResult,
    pub cast_frogstomp: fn(&mut World, CastCx) -> CastResult,
    pub cast_largo_song: fn(&mut World, CastCx) -> CastResult,
    pub encore_repeat: fn(&mut World, Entity, AbilityId, Target),
    pub encore_repeat_item:
        fn(&mut World, Entity, (dotaoss_proto::ItemId, &dotaoss_core::ItemDef), Target),
    pub groovin_stacks: fn(&World, Entity) -> u16,
    pub on_attack_landed_largo: fn(&mut World, Entity, Entity, dotaoss_core::Damage),
    pub on_damage_largo: fn(&mut World, &[crate::game::Landed]),
    pub on_mana_spent_largo: fn(&mut World, Entity, i32),
    pub rune_target: fn(&World, Entity, AbilityId, Target) -> Option<Entity>,
    pub teardown_largo: fn(&mut World, Entity, bool),
    pub tick_largo: fn(&mut World),
    pub toggle_amphibian_rhapsody: fn(&mut World, CastCx) -> CastResult,
}

impl World {
    #[inline]
    pub fn cast_catchy_lick(&mut self, a0: CastCx) -> CastResult {
        (self.kits.largo.cast_catchy_lick)(self, a0)
    }
    #[inline]
    pub fn cast_croak_of_genius(&mut self, a0: CastCx) -> CastResult {
        (self.kits.largo.cast_croak_of_genius)(self, a0)
    }
    #[inline]
    pub fn cast_frogstomp(&mut self, a0: CastCx) -> CastResult {
        (self.kits.largo.cast_frogstomp)(self, a0)
    }
    #[inline]
    pub fn cast_largo_song(&mut self, a0: CastCx) -> CastResult {
        (self.kits.largo.cast_largo_song)(self, a0)
    }
    #[inline]
    pub fn encore_repeat(&mut self, a0: Entity, a1: AbilityId, a2: Target) {
        (self.kits.largo.encore_repeat)(self, a0, a1, a2)
    }
    #[inline]
    pub fn encore_repeat_item(
        &mut self,
        a0: Entity,
        a1: (dotaoss_proto::ItemId, &dotaoss_core::ItemDef),
        a2: Target,
    ) {
        (self.kits.largo.encore_repeat_item)(self, a0, a1, a2)
    }
    #[inline]
    pub fn groovin_stacks(&self, a0: Entity) -> u16 {
        (self.kits.largo.groovin_stacks)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_largo(&mut self, a0: Entity, a1: Entity, a2: dotaoss_core::Damage) {
        (self.kits.largo.on_attack_landed_largo)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_damage_largo(&mut self, a0: &[crate::game::Landed]) {
        (self.kits.largo.on_damage_largo)(self, a0)
    }
    #[inline]
    pub fn on_mana_spent_largo(&mut self, a0: Entity, a1: i32) {
        (self.kits.largo.on_mana_spent_largo)(self, a0, a1)
    }
    #[inline]
    pub fn rune_target(&self, a0: Entity, a1: AbilityId, a2: Target) -> Option<Entity> {
        (self.kits.largo.rune_target)(self, a0, a1, a2)
    }
    #[inline]
    pub fn teardown_largo(&mut self, a0: Entity, a1: bool) {
        (self.kits.largo.teardown_largo)(self, a0, a1)
    }
    #[inline]
    pub fn tick_largo(&mut self) {
        (self.kits.largo.tick_largo)(self)
    }
    #[inline]
    pub fn toggle_amphibian_rhapsody(&mut self, a0: CastCx) -> CastResult {
        (self.kits.largo.toggle_amphibian_rhapsody)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_catchy_lick: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `largo::cast_catchy_lick` invoked with stub KitCalls")
    },
    cast_croak_of_genius: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `largo::cast_croak_of_genius` invoked with stub KitCalls")
    },
    cast_frogstomp: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `largo::cast_frogstomp` invoked with stub KitCalls")
    },
    cast_largo_song: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `largo::cast_largo_song` invoked with stub KitCalls")
    },
    encore_repeat: |_: &mut World, _: Entity, _: AbilityId, _: Target| {
        panic!("kit call `largo::encore_repeat` invoked with stub KitCalls")
    },
    encore_repeat_item: |_: &mut World,
                         _: Entity,
                         _: (dotaoss_proto::ItemId, &dotaoss_core::ItemDef),
                         _: Target| {
        panic!("kit call `largo::encore_repeat_item` invoked with stub KitCalls")
    },
    groovin_stacks: |_: &World, _: Entity| -> u16 {
        panic!("kit call `largo::groovin_stacks` invoked with stub KitCalls")
    },
    on_attack_landed_largo: |_: &mut World, _: Entity, _: Entity, _: dotaoss_core::Damage| {
        panic!("kit call `largo::on_attack_landed_largo` invoked with stub KitCalls")
    },
    on_damage_largo: |_: &mut World, _: &[crate::game::Landed]| {
        panic!("kit call `largo::on_damage_largo` invoked with stub KitCalls")
    },
    on_mana_spent_largo: |_: &mut World, _: Entity, _: i32| {
        panic!("kit call `largo::on_mana_spent_largo` invoked with stub KitCalls")
    },
    rune_target: |_: &World, _: Entity, _: AbilityId, _: Target| -> Option<Entity> {
        panic!("kit call `largo::rune_target` invoked with stub KitCalls")
    },
    teardown_largo: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `largo::teardown_largo` invoked with stub KitCalls")
    },
    tick_largo: |_: &mut World| panic!("kit call `largo::tick_largo` invoked with stub KitCalls"),
    toggle_amphibian_rhapsody: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `largo::toggle_amphibian_rhapsody` invoked with stub KitCalls")
    },
};
