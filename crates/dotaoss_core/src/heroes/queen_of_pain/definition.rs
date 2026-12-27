pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[SHADOW_STRIKE, QOP_BLINK, SCREAM_OF_PAIN, SONIC_WAVE, SUCCUBUS],
    effects: &[
        dispellable_debuff(153, "modifier_queenofpain_shadow_strike")
            .with_fixed_duration()
            .with_stat(stats::shadow_strike),
        EffectDef {
            dispellable: false,
            stack: crate::StackPolicy::Multiple,
            ..debuff(154, "modifier_queenofpain_sonic_wave_damage")
                .with_immunity(crate::ImmunityPolicy::Pierces)
        },
        EffectDef {
            dispellable: false,
            ..debuff(155, "modifier_queenofpain_sonic_wave_knockback")
                .with_immunity(crate::ImmunityPolicy::Pierces)
        }
            .with_states(crate::StateRow::always(crate::State::PHASED)),
        EffectDef {
            kept_through_death: true,
            ..hidden(156, "modifier_queenofpain_succubus")
        },
    ],
    data: &data::NPC_DOTA_HERO_QUEENOFPAIN,
    ability_data: data::ABILITY_ROWS,
};
