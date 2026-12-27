use crate::{State, StateRow};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[FISSURE, ENCHANT_TOTEM, AFTERSHOCK, ECHO_SLAM, SLUGGER],
    effects: &[
        EffectDef {
            states: StateRow::always(State::STUNNED),
            strong_dispellable: true,
            ..debuff(236, "modifier_earthshaker_fissure_stun")
        },
        EffectDef {
            dispellable: false,
            ..buff(237, "modifier_earthshaker_fissure_shard_pathing")
        },
        fleeting(238, "modifier_earthshaker_enchant_totem"),
        EffectDef {
            dispellable: false,
            ..buff(239, "modifier_earthshaker_enchant_totem_leap")
        },
        EffectDef {
            states: StateRow::always(State::STUNNED),
            strong_dispellable: true,
            ..debuff(240, "modifier_earthshaker_aftershock")
        },
        EffectDef {
            dispellable: false,
            kept_through_death: true,
            ..buff(241, "modifier_earthshaker_slugger")
        },
    ],
    data: &data::NPC_DOTA_HERO_EARTHSHAKER,
    ability_data: data::ABILITY_ROWS,
};
