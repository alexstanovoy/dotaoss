//! Kez (`npc_dota_hero_kez`), Dota 7.42a.
//!
//! Two disciplines share the four HUD slots 0, 1, 2 and 5: the Katana and the Sai. Switch
//! Discipline stays at slot 3 and trades them. Each Katana ability is learned together with its
//! Sai counterpart and shares its cooldown.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const KEZ: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_KEZ, 500);

/// The Katana discipline's abilities, in the HUD order of [`DISCIPLINE_HUD`].
pub const KATANA: [AbilityId; 4] = [
    AbilityId::ECHO_SLASH,
    AbilityId::GRAPPLING_CLAW,
    AbilityId::KAZURAI_KATANA,
    AbilityId::RAPTOR_DANCE,
];

/// The Sai discipline's abilities, each the counterpart of the Katana's at its index.
pub const SAI: [AbilityId; 4] = [
    AbilityId::FALCON_RUSH,
    AbilityId::TALON_TOSS,
    AbilityId::SHODO_SAI,
    AbilityId::RAVENS_VEIL,
];

/// The HUD slots a discipline fills (Oracle B17: 0, 1, 2 and 5).
pub const DISCIPLINE_HUD: [u8; 4] = [0, 1, 2, 5];

/// Switch Discipline's HUD slot.
pub const SWITCH_HUD: u8 = 3;

/// The other discipline's ability in the same HUD slot: the pair that learns and cools down
/// together.
#[must_use]
pub const fn counterpart(id: AbilityId) -> Option<AbilityId> {
    let mut at = 0;
    while at < KATANA.len() {
        if KATANA[at].0 == id.0 {
            return Some(SAI[at]);
        }
        if SAI[at].0 == id.0 {
            return Some(KATANA[at]);
        }
        at += 1;
    }
    None
}

pub const ECHO_SLASH: AbilityDef = ability_from_data(AbilityId::ECHO_SLASH, &data::KEZ_ECHO_SLASH);
/// Not modelled: the claw's flight (`projectile_speed`). The pull starts at the cast, as if the
/// claw had already caught; `tests/kez.rs` pins this.
pub const GRAPPLING_CLAW: AbilityDef =
    ability_from_data(AbilityId::GRAPPLING_CLAW, &data::KEZ_GRAPPLING_CLAW);
/// Aghanim's Shard's `backstab_angle` decides only whether the impale stuns (from behind) or
/// roots. Not modelled: the angle for the Shard's bleed and lifesteal bonuses, which apply from
/// any side; `tests/kez.rs` pins this.
pub const KAZURAI_KATANA: AbilityDef =
    ability_from_data(AbilityId::KAZURAI_KATANA, &data::KEZ_KAZURAI_KATANA)
        .with_block(BlockTiming::Cast);
/// Not modelled: Aghanim's Scepter, after which the next ability cast within
/// `scepter_cooldown_timer` of a switch spares its counterpart the cooldown. With a Scepter the
/// pair still cools down together; `tests/kez.rs` pins this.
pub const SWITCH_DISCIPLINE: AbilityDef =
    ability_from_data(AbilityId::SWITCH_DISCIPLINE, &data::KEZ_SWITCH_WEAPONS).unstealable();
/// Raptor Dance's cast point is its uncontrollable windup, during which Kez is invulnerable for
/// `invuln_period`: the cast happens at once and the dance waits it out.
pub const RAPTOR_DANCE: AbilityDef =
    ability_from_data(AbilityId::RAPTOR_DANCE, &data::KEZ_RAPTOR_DANCE).with_point(0);
pub const FALCON_RUSH: AbilityDef =
    ability_from_data(AbilityId::FALCON_RUSH, &data::KEZ_FALCON_RUSH);
pub const TALON_TOSS: AbilityDef = ability_from_data(AbilityId::TALON_TOSS, &data::KEZ_TALON_TOSS);
pub const SHODO_SAI: AbilityDef = ability_from_data(AbilityId::SHODO_SAI, &data::KEZ_SHODO_SAI);
pub const RAVENS_VEIL: AbilityDef =
    ability_from_data(AbilityId::RAVENS_VEIL, &data::KEZ_RAVENS_VEIL);
pub const SHODO_SAI_PARRY_CANCEL: AbilityDef = ability_from_data(
    AbilityId::SHODO_SAI_PARRY_CANCEL,
    &data::KEZ_SHODO_SAI_PARRY_CANCEL,
);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::KEZ,
    key: data::NPC_DOTA_HERO_KEZ.key,
    unit: &KEZ,
    abilities: &[
        AbilityId::ECHO_SLASH,
        AbilityId::GRAPPLING_CLAW,
        AbilityId::KAZURAI_KATANA,
        AbilityId::SWITCH_DISCIPLINE,
        AbilityId::RAPTOR_DANCE,
        AbilityId::FALCON_RUSH,
        AbilityId::TALON_TOSS,
        AbilityId::SHODO_SAI,
        AbilityId::RAVENS_VEIL,
        AbilityId::SHODO_SAI_PARRY_CANCEL,
    ],
    innate: Some(AbilityId::SWITCH_DISCIPLINE),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    // A drafted body's discipline lives only in this modifier, which death leaves on it.
    EffectDef {
        kept_through_death: true,
        ..buff(EffectId::KEZ_SAI_STANCE.0, "modifier_kez_sai_stance")
    },
    buff(
        EffectId::KEZ_KATANA_SWAP.0,
        "modifier_kez_switch_weapons_katana_bonus",
    ),
    buff(
        EffectId::KEZ_SAI_SWAP.0,
        "modifier_kez_switch_weapons_sai_bonus",
    ),
    dispellable_debuff(
        EffectId::ECHO_SLASH_SLOW.0,
        "modifier_kez_echo_slash_tag_slow",
    ),
    dispellable_debuff(
        EffectId::GRAPPLING_CLAW_SLOW.0,
        "modifier_kez_grappling_claw_debuff",
    ),
    dispellable_debuff(
        EffectId::KAZURAI_BLEED.0,
        "modifier_kez_kazurai_katana_bleed",
    ),
    buff(EffectId::RAPTOR_DANCE.0, "modifier_kez_raptor_dance"),
    EffectDef {
        dispellable: true,
        ..buff(EffectId::FALCON_RUSH.0, "modifier_kez_falcon_rush")
    },
    dispellable_debuff(
        EffectId::TALON_TOSS_SILENCE.0,
        "modifier_kez_talon_toss_silence",
    ),
    EffectDef {
        strong_dispellable: true,
        ..crate::effect::debuff(EffectId::SHODO_SAI_MARK.0, "modifier_kez_shodo_sai_mark")
    },
    buff(EffectId::SHODO_SAI_PARRY.0, "modifier_kez_shodo_sai_parry"),
    buff(EffectId::RAVENS_VEIL.0, "modifier_kez_ravens_veil_buff"),
    dispellable_debuff(
        EffectId::RAVENS_VEIL_BLIND.0,
        "modifier_kez_ravens_veil_blind",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ECHO_SLASH,
        GRAPPLING_CLAW,
        KAZURAI_KATANA,
        SWITCH_DISCIPLINE,
        RAPTOR_DANCE,
        FALCON_RUSH,
        TALON_TOSS,
        SHODO_SAI,
        RAVENS_VEIL,
        SHODO_SAI_PARRY_CANCEL,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_KEZ,
    ability_data: data::ABILITY_ROWS,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_discipline_ability_has_one_counterpart_in_the_same_slot() {
        for (katana, sai) in KATANA.iter().zip(&SAI) {
            assert_eq!(counterpart(*katana), Some(*sai));
            assert_eq!(counterpart(*sai), Some(*katana));
            assert_eq!(crate::learn_group(*sai), *katana);
        }
        assert_eq!(counterpart(AbilityId::SWITCH_DISCIPLINE), None);
    }

    #[test]
    fn the_sai_abilities_are_hidden_until_their_discipline_is_held() {
        for sai in SAI {
            assert!(crate::ability_def(sai).expect("registered").hidden);
        }
        for katana in KATANA {
            assert!(!crate::ability_def(katana).expect("registered").hidden);
        }
    }
}
