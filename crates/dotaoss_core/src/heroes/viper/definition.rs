pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        POISON_ATTACK,
        NETHERTOXIN,
        CORROSIVE_SKIN,
        NOSE_DIVE,
        PREDATOR,
        VIPER_STRIKE,
    ],
    effects: &[
        EffectDef {
            dispellable: true,
            ..debuff(261, "modifier_viper_poison_attack_slow")
                .with_stat(stats::poison_attack_slow)
        },
        debuff(262, "modifier_viper_nethertoxin").with_stat(stats::nethertoxin),
        EffectDef {
            dispellable: true,
            ..debuff(263, "modifier_viper_corrosive_skin_slow")
                .with_stat(stats::corrosive_skin_slow)
        },
        debuff(264, "modifier_viper_viper_strike_slow")
            .with_stat(stats::viper_strike)
            .with_immunity(crate::ImmunityPolicy::Pierces)
            .with_tick_schedule(crate::TickSchedule::ImmediateNoFinal)
            .with_states(crate::StateRow::always(crate::State::BROKEN)),
        buff(265, "modifier_viper_nose_dive")
            .with_states(
                crate::StateRow::always(
                    crate::State::STUNNED.union(crate::State::PHASED),
                ),
            ),
    ],
    data: &data::NPC_DOTA_HERO_VIPER,
    ability_data: data::ABILITY_ROWS,
};
