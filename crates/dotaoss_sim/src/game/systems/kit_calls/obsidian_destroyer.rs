//! Generated `KitCalls` table and forwarders for `obsidian_destroyer`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, HitEffect, World};
use dotaoss_proto::AbilityId;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_arcane_orb: fn(&mut World, CastCx) -> CastResult,
    pub cast_astral_imprisonment: fn(&mut World, CastCx) -> CastResult,
    pub cast_objurgation: fn(&mut World, CastCx) -> CastResult,
    pub cast_sanity_eclipse: fn(&mut World, CastCx) -> CastResult,
    pub complete_objurgation_scepter_triggers: fn(&mut World, &[Entity]),
    pub maybe_consume_arcane_orb: fn(&mut World, Entity, Entity) -> HitEffect,
    pub on_astral_imprisonment_expired: fn(&mut World, Entity),
    pub on_attack_landed_obsidian_destroyer: fn(&mut World, Entity, Entity, HitEffect),
    pub on_spell_cast_equilibrium: fn(&mut World, Entity, AbilityId),
    pub refresh_objurgation_on_death: fn(&mut World, Entity),
    pub sync_astral_mana_steal: fn(&mut World, Entity, bool),
    pub teardown_obsidian_destroyer: fn(&mut World, Entity, bool),
    pub tick_obsidian_destroyer: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_arcane_orb(&mut self, a0: CastCx) -> CastResult {
        (self.kits.obsidian_destroyer.cast_arcane_orb)(self, a0)
    }
    #[inline]
    pub fn cast_astral_imprisonment(&mut self, a0: CastCx) -> CastResult {
        (self.kits.obsidian_destroyer.cast_astral_imprisonment)(self, a0)
    }
    #[inline]
    pub fn cast_objurgation(&mut self, a0: CastCx) -> CastResult {
        (self.kits.obsidian_destroyer.cast_objurgation)(self, a0)
    }
    #[inline]
    pub fn cast_sanity_eclipse(&mut self, a0: CastCx) -> CastResult {
        (self.kits.obsidian_destroyer.cast_sanity_eclipse)(self, a0)
    }
    #[inline]
    pub fn complete_objurgation_scepter_triggers(&mut self, a0: &[Entity]) {
        (self
            .kits
            .obsidian_destroyer
            .complete_objurgation_scepter_triggers)(self, a0)
    }
    #[inline]
    pub fn maybe_consume_arcane_orb(&mut self, a0: Entity, a1: Entity) -> HitEffect {
        (self.kits.obsidian_destroyer.maybe_consume_arcane_orb)(self, a0, a1)
    }
    #[inline]
    pub fn on_astral_imprisonment_expired(&mut self, a0: Entity) {
        (self.kits.obsidian_destroyer.on_astral_imprisonment_expired)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_obsidian_destroyer(&mut self, a0: Entity, a1: Entity, a2: HitEffect) {
        (self
            .kits
            .obsidian_destroyer
            .on_attack_landed_obsidian_destroyer)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_spell_cast_equilibrium(&mut self, a0: Entity, a1: AbilityId) {
        (self.kits.obsidian_destroyer.on_spell_cast_equilibrium)(self, a0, a1)
    }
    #[inline]
    pub fn refresh_objurgation_on_death(&mut self, a0: Entity) {
        (self.kits.obsidian_destroyer.refresh_objurgation_on_death)(self, a0)
    }
    #[inline]
    pub fn sync_astral_mana_steal(&mut self, a0: Entity, a1: bool) {
        (self.kits.obsidian_destroyer.sync_astral_mana_steal)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_obsidian_destroyer(&mut self, a0: Entity, a1: bool) {
        (self.kits.obsidian_destroyer.teardown_obsidian_destroyer)(self, a0, a1)
    }
    #[inline]
    pub fn tick_obsidian_destroyer(&mut self) {
        (self.kits.obsidian_destroyer.tick_obsidian_destroyer)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_arcane_orb: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `obsidian_destroyer::cast_arcane_orb` invoked with stub KitCalls")
    },
    cast_astral_imprisonment: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `obsidian_destroyer::cast_astral_imprisonment` invoked with stub KitCalls")
    },
    cast_objurgation: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `obsidian_destroyer::cast_objurgation` invoked with stub KitCalls")
    },
    cast_sanity_eclipse: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `obsidian_destroyer::cast_sanity_eclipse` invoked with stub KitCalls")
    },
    complete_objurgation_scepter_triggers: |_: &mut World, _: &[Entity]| {
        panic!(
            "kit call `obsidian_destroyer::complete_objurgation_scepter_triggers` invoked with stub KitCalls"
        )
    },
    maybe_consume_arcane_orb: |_: &mut World, _: Entity, _: Entity| -> HitEffect {
        panic!("kit call `obsidian_destroyer::maybe_consume_arcane_orb` invoked with stub KitCalls")
    },
    on_astral_imprisonment_expired: |_: &mut World, _: Entity| {
        panic!(
            "kit call `obsidian_destroyer::on_astral_imprisonment_expired` invoked with stub KitCalls"
        )
    },
    on_attack_landed_obsidian_destroyer: |_: &mut World, _: Entity, _: Entity, _: HitEffect| {
        panic!(
            "kit call `obsidian_destroyer::on_attack_landed_obsidian_destroyer` invoked with stub KitCalls"
        )
    },
    on_spell_cast_equilibrium: |_: &mut World, _: Entity, _: AbilityId| {
        panic!(
            "kit call `obsidian_destroyer::on_spell_cast_equilibrium` invoked with stub KitCalls"
        )
    },
    refresh_objurgation_on_death: |_: &mut World, _: Entity| {
        panic!(
            "kit call `obsidian_destroyer::refresh_objurgation_on_death` invoked with stub KitCalls"
        )
    },
    sync_astral_mana_steal: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `obsidian_destroyer::sync_astral_mana_steal` invoked with stub KitCalls")
    },
    teardown_obsidian_destroyer: |_: &mut World, _: Entity, _: bool| {
        panic!(
            "kit call `obsidian_destroyer::teardown_obsidian_destroyer` invoked with stub KitCalls"
        )
    },
    tick_obsidian_destroyer: |_: &mut World| {
        panic!("kit call `obsidian_destroyer::tick_obsidian_destroyer` invoked with stub KitCalls")
    },
};
