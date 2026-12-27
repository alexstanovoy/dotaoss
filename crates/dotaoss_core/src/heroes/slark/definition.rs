use crate::{State, StateRow};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        DARK_PACT,
        POUNCE,
        SALTWATER_SHIV,
        DEPTH_SHROUD,
        ESSENCE_SHIFT,
        SHADOW_DANCE,
    ],
    effects: &[
        buff(278, "modifier_slark_dark_pact"),
        buff(279, "modifier_slark_pounce"),
        debuff(280, "modifier_slark_pounce_leash")
            .with_states(StateRow::always(State::LEASHED)),
        EffectDef {
            stack: crate::StackPolicy::Multiple,
            ..dispellable_debuff(281, "modifier_slark_saltwater_shiv_effect")
        },
        EffectDef {
            stack: crate::StackPolicy::Multiple,
            ..buff(282, "modifier_slark_saltwater_shiv_buff")
        },
        EffectDef {
            stack: crate::StackPolicy::Multiple,
            ..buff(283, "modifier_slark_essence_shift_buff")
        },
        EffectDef {
            kept_through_death: true,
            stack: crate::StackPolicy::Multiple,
            ..debuff(284, "modifier_slark_essence_shift_debuff_counter")
                .with_immunity(crate::ImmunityPolicy::Pierces)
                .with_stat(stats::essence_shift_debuff)
        },
        gathered(285, "modifier_slark_essence_shift_permanent_buff"),
        buff(286, "modifier_slark_shadow_dance")
            .with_stat(stats::shadow_dance)
            .with_states(StateRow::always(State::CONCEALED)),
        buff(287, "modifier_slark_shadow_dance_passive_regen"),
    ],
    data: &data::NPC_DOTA_HERO_SLARK,
    ability_data: data::ABILITY_ROWS,
};
