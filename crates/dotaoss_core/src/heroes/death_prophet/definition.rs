hero_entry!(
    HERO_DEF,
    &[CRYPT_SWARM, SILENCE, SPIRIT_SIPHON, WITCHCRAFT, EXORCISM],
    &[
        dispellable_debuff(266, "modifier_death_prophet_crypt_swarm_slow").with_stat(stats::crypt_swarm_slow),
        dispellable_debuff(267, "modifier_death_prophet_silence"),
        buff(268, "modifier_death_prophet_spirit_siphon"),
        EffectDef {
            dispellable: false,
            ..debuff(269, "modifier_death_prophet_spirit_siphon_slow")
        },
        buff(270, "modifier_death_prophet_exorcism"),
        EffectDef {
            kept_through_death: true,
            ..hidden(271, "modifier_death_prophet_witchcraft")
        },
    ],
);
