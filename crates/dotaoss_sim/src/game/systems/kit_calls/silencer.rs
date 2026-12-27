//! Generated `KitCalls` table and forwarders for `silencer`.

use crate::game::{CastCx, CastResult, Entity, HitEffect, Modifier, World};
use dotaoss_proto::AbilityId;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_arcane_curse: fn(&mut World, CastCx) -> CastResult,
    pub cast_glaives_of_wisdom: fn(&mut World, CastCx) -> CastResult,
    pub cast_global_silence: fn(&mut World, CastCx) -> CastResult,
    pub cast_last_word: fn(&mut World, CastCx) -> CastResult,
    pub extend_arcane_curse_on_cast: fn(&mut World, Entity),
    pub maybe_consume_glaives_of_wisdom: fn(&mut World, Entity, Entity) -> HitEffect,
    pub on_attack_landed_silencer: fn(&mut World, Entity, Entity, HitEffect),
    pub on_hero_death_silencer: fn(&mut World, &crate::game::FallenBody, Option<Entity>),
    pub remove_glaives_partner: fn(&mut World, Entity, &Modifier),
    pub teardown_silencer: fn(&mut World, Entity, bool),
    pub tick_silencer: fn(&mut World),
    pub trigger_last_word: fn(&mut World, Entity, Option<Entity>, u8),
    pub trigger_last_word_after_channel: fn(&mut World, Entity, AbilityId),
    pub trigger_last_word_on_cast: fn(&mut World, Entity),
}

impl World {
    #[inline]
    pub fn cast_arcane_curse(&mut self, a0: CastCx) -> CastResult {
        (self.kits.silencer.cast_arcane_curse)(self, a0)
    }
    #[inline]
    pub fn cast_glaives_of_wisdom(&mut self, a0: CastCx) -> CastResult {
        (self.kits.silencer.cast_glaives_of_wisdom)(self, a0)
    }
    #[inline]
    pub fn cast_global_silence(&mut self, a0: CastCx) -> CastResult {
        (self.kits.silencer.cast_global_silence)(self, a0)
    }
    #[inline]
    pub fn cast_last_word(&mut self, a0: CastCx) -> CastResult {
        (self.kits.silencer.cast_last_word)(self, a0)
    }
    #[inline]
    pub fn extend_arcane_curse_on_cast(&mut self, a0: Entity) {
        (self.kits.silencer.extend_arcane_curse_on_cast)(self, a0)
    }
    #[inline]
    pub fn maybe_consume_glaives_of_wisdom(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.silencer.maybe_consume_glaives_of_wisdom)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_silencer(&mut self, a0: Entity, a1: Entity, a2: HitEffect) {
        (self.kits.silencer.on_attack_landed_silencer)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_hero_death_silencer(&mut self, a0: &crate::game::FallenBody, a1: Option<Entity>) {
        (self.kits.silencer.on_hero_death_silencer)(self, a0, a1)
    }
    #[inline]
    pub fn remove_glaives_partner(&mut self, a0: Entity, a1: &Modifier) {
        (self.kits.silencer.remove_glaives_partner)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_silencer(&mut self, a0: Entity, a1: bool) {
        (self.kits.silencer.teardown_silencer)(self, a0, a1)
    }
    #[inline]
    pub fn tick_silencer(&mut self) {
        (self.kits.silencer.tick_silencer)(self)
    }
    #[inline]
    pub fn trigger_last_word(&mut self, a0: Entity, a1: Option<Entity>, a2: u8) {
        (self.kits.silencer.trigger_last_word)(self, a0, a1, a2)
    }
    #[inline]
    pub fn trigger_last_word_after_channel(&mut self, a0: Entity, a1: AbilityId) {
        (self.kits.silencer.trigger_last_word_after_channel)(self, a0, a1)
    }
    #[inline]
    pub fn trigger_last_word_on_cast(&mut self, a0: Entity) {
        (self.kits.silencer.trigger_last_word_on_cast)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_arcane_curse: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `silencer::cast_arcane_curse` invoked with stub KitCalls")
    },
    cast_glaives_of_wisdom: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `silencer::cast_glaives_of_wisdom` invoked with stub KitCalls")
    },
    cast_global_silence: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `silencer::cast_global_silence` invoked with stub KitCalls")
    },
    cast_last_word: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `silencer::cast_last_word` invoked with stub KitCalls")
    },
    extend_arcane_curse_on_cast: |_: &mut World, _: Entity| {
        panic!("kit call `silencer::extend_arcane_curse_on_cast` invoked with stub KitCalls")
    },
    maybe_consume_glaives_of_wisdom: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!("kit call `silencer::maybe_consume_glaives_of_wisdom` invoked with stub KitCalls")
    },
    on_attack_landed_silencer: |_: &mut World, _: Entity, _: Entity, _: HitEffect| {
        panic!("kit call `silencer::on_attack_landed_silencer` invoked with stub KitCalls")
    },
    on_hero_death_silencer: |_: &mut World, _: &crate::game::FallenBody, _: Option<Entity>| {
        panic!("kit call `silencer::on_hero_death_silencer` invoked with stub KitCalls")
    },
    remove_glaives_partner: |_: &mut World, _: Entity, _: &Modifier| {
        panic!("kit call `silencer::remove_glaives_partner` invoked with stub KitCalls")
    },
    teardown_silencer: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `silencer::teardown_silencer` invoked with stub KitCalls")
    },
    tick_silencer: |_: &mut World| {
        panic!("kit call `silencer::tick_silencer` invoked with stub KitCalls")
    },
    trigger_last_word: |_: &mut World, _: Entity, _: Option<Entity>, _: u8| {
        panic!("kit call `silencer::trigger_last_word` invoked with stub KitCalls")
    },
    trigger_last_word_after_channel: |_: &mut World, _: Entity, _: AbilityId| {
        panic!("kit call `silencer::trigger_last_word_after_channel` invoked with stub KitCalls")
    },
    trigger_last_word_on_cast: |_: &mut World, _: Entity| {
        panic!("kit call `silencer::trigger_last_word_on_cast` invoked with stub KitCalls")
    },
};
