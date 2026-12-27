pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        GUSH,
        KRAKEN_SHELL,
        ANCHOR_SMASH,
        DEAD_IN_THE_WATER,
        RAVAGE,
        LEVIATHANS_CATCH,
    ],
    effects: &[
        dispellable_debuff(254, "modifier_tidehunter_gush").with_stat(stats::gush),
        EffectDef {
            kept_through_death: true,
            ..buff(255, "modifier_tidehunter_kraken_shell")
        },
        buff(256, "modifier_tidehunter_kraken_shell_boost")
            .with_stat(stats::kraken_shell_boost),
        dispellable_debuff(257, "modifier_tidehunter_anchor_smash"),
        EffectDef {
            strong_dispellable: true,
            ..debuff(258, "modifier_tidehunter_ravage")
        }
            .with_fixed_duration()
            .with_states(
                crate::StateRow::always(
                    crate::State::STUNNED.union(crate::State::PHASED),
                ),
            ),
        debuff(259, "modifier_tidehunter_dead_in_the_water")
            .with_states(crate::StateRow::always(crate::State::LEASHED)),
        gathered(260, "modifier_tidehunter_leviathans_catch"),
    ],
    data: &data::NPC_DOTA_HERO_TIDEHUNTER,
    ability_data: data::ABILITY_ROWS,
};
