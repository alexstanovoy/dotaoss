use crate::{State, StateRow};

hero_entry!(
    HERO_DEF,
    &[FISSURE, ENCHANT_TOTEM, AFTERSHOCK, ECHO_SLAM, SLUGGER],
    &[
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
);
