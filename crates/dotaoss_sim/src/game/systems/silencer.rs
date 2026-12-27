//! Silencer (`npc_dota_hero_silencer`) abilities: Arcane Curse, Glaives of Wisdom,
//! Last Word, Brain Drain (innate), and Global Silence.

use dotaoss_core::ModifierKind;
use dotaoss_proto::{AbilityId, EffectId, Inflictor};

use crate::game::{Entity, Modifier, Modifiers, Table, World, has_debuff_immunity, wire_id};
use dotaoss_core::heroes::silencer::data::SILENCER_BRAIN_DRAIN_V;

pub fn is_direct_curse(held: &Modifier) -> bool {
    held.kind.effect_id() == EffectId::ARCANE_CURSE
        && held.inflictor == Some(Inflictor::Ability(AbilityId::ARCANE_CURSE))
}

pub fn scepter_curse_overlapped(held: &Modifier, modifiers: Option<&Modifiers>) -> bool {
    held.kind.effect_id() == EffectId::ARCANE_CURSE
        && held.inflictor == Some(Inflictor::Ability(AbilityId::GLOBAL_SILENCE))
        && modifiers.is_some_and(|mods| mods.active().any(is_direct_curse))
}

pub fn glaives_transfer_active(
    wearer: Entity,
    held: &Modifier,
    modifiers: &Table<Modifiers>,
    entities: &crate::game::EntityAllocator,
) -> bool {
    let ModifierKind::GlaivesTransfer {
        partner,
        expires_at,
        amount,
    } = held.kind
    else {
        return false;
    };
    let Some(partner) = entities.resolve(crate::game::Index(partner.index()), partner.generation())
    else {
        return false;
    };
    // The victim's debuff immunity holds off what he lost, never what Silencer has of him.
    let held_off = amount < 0 && modifiers.get(wearer).is_some_and(has_debuff_immunity);
    !held_off
        && modifiers.get(partner).is_some_and(|mods| {
            mods.active().any(|other| {
                other.kind
                    == ModifierKind::GlaivesTransfer {
                        partner: wire_id(wearer),
                        expires_at,
                        amount: -amount,
                    }
            })
        })
}

impl World {
    /// Brain Drain "Suffer in Silence" damage bonus/reduction in basis points (`5 + 0.5*lvl + 7` percent
    /// with L10L talent) for `unit` if it owns non-broken `BRAIN_DRAIN`.
    pub fn brain_drain_damage_bp(&self, unit: Entity) -> i32 {
        if !self.alive(unit)
            || self.wears_illusion(unit)
            || !self.passive_active(unit, AbilityId::BRAIN_DRAIN)
            || !self.has_ability_or_innate(unit, AbilityId::BRAIN_DRAIN)
        {
            return 0;
        }
        self.lv(unit, &SILENCER_BRAIN_DRAIN_V.damage_pct, 0).0 / 10
    }
}
