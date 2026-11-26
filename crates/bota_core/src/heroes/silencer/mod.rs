//! Silencer (`npc_dota_hero_silencer`): Arcane Curse, Glaives of Wisdom, Last Word,
//! Brain Drain (innate), and Global Silence.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, gathered};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const SILENCER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_SILENCER, 500);

pub const ARCANE_CURSE: AbilityDef =
    ability_from_data(AbilityId::ARCANE_CURSE, &data::SILENCER_CURSE_OF_THE_SILENT);

pub const GLAIVES_OF_WISDOM: AbilityDef = ability_from_data(
    AbilityId::GLAIVES_OF_WISDOM,
    &data::SILENCER_GLAIVES_OF_WISDOM,
)
.with_attack_windup();

pub const LAST_WORD: AbilityDef =
    ability_from_data(AbilityId::LAST_WORD, &data::SILENCER_LAST_WORD)
        .with_block(BlockTiming::Cast);

pub const BRAIN_DRAIN: AbilityDef =
    ability_from_data(AbilityId::BRAIN_DRAIN, &data::SILENCER_BRAIN_DRAIN).with_hidden(false);

pub const GLOBAL_SILENCE: AbilityDef =
    ability_from_data(AbilityId::GLOBAL_SILENCE, &data::SILENCER_GLOBAL_SILENCE);

pub const ABILITIES: &[AbilityDef] = &[
    ARCANE_CURSE,
    GLAIVES_OF_WISDOM,
    LAST_WORD,
    BRAIN_DRAIN,
    GLOBAL_SILENCE,
];

pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::ARCANE_CURSE.0,
        "modifier_silencer_curse_of_the_silent",
    ),
    buff(
        EffectId::GLAIVES_INT_BUFF.0,
        "modifier_silencer_glaives_of_wisdom_buff_counter",
    ),
    debuff(
        EffectId::GLAIVES_INT_DEBUFF.0,
        "modifier_silencer_glaives_of_wisdom_debuff_counter",
    ),
    dispellable_debuff(EffectId::LAST_WORD.0, "modifier_silencer_last_word"),
    dispellable_debuff(
        EffectId::LAST_WORD_SILENCE.0,
        "modifier_silencer_last_word_disarm",
    ),
    gathered(
        EffectId::BRAIN_DRAIN_GAIN.0,
        "modifier_silencer_brain_drain",
    ),
    EffectDef {
        kept_through_death: true,
        ..debuff(
            EffectId::BRAIN_DRAIN_LOSS.0,
            "modifier_silencer_brain_drain_loss",
        )
    },
    dispellable_debuff(
        EffectId::GLOBAL_SILENCE.0,
        "modifier_silencer_global_silence",
    ),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SILENCER,
    key: "npc_dota_hero_silencer",
    unit: &SILENCER,
    abilities: &[
        AbilityId::ARCANE_CURSE,
        AbilityId::GLAIVES_OF_WISDOM,
        AbilityId::LAST_WORD,
        AbilityId::BRAIN_DRAIN,
        AbilityId::GLOBAL_SILENCE,
    ],
    innate: Some(AbilityId::BRAIN_DRAIN),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SILENCER,
    ability_data: data::ABILITY_ROWS,
};
