unit!(840);

abilities!(
    SHOCKWAVE,
    EMPOWER,
    SKEWER,
    HORN_TOSS.with_scepter(true).with_hidden(false),
    REVERSE_POLARITY,
    SOLID_CORE,
);

pub const ABILITIES: &[AbilityDef] = &[
    SHOCKWAVE,
    EMPOWER,
    SKEWER,
    HORN_TOSS,
    REVERSE_POLARITY,
    SOLID_CORE,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, MAGNATAUR_SHOCKWAVE).with_stat(stats::shockwave_slow),
    effect!(dispellable_debuff, MAGNATAUR_SHOCKWAVE_PULL),
    effect!(fleeting, MAGNATAUR_EMPOWER).with_stat(stats::empower),
    effect!(debuff, MAGNATAUR_SKEWER_IMPACT)
        .with_states(crate::StateRow::always(crate::State::STUNNED)),
    effect!(dispellable_debuff, MAGNATAUR_SKEWER_SLOW).with_stat(stats::skewer_slow),
    effect!(strong_debuff, MAGNATAUR_HORN_TOSS)
        .with_states(crate::StateRow::always(crate::State::STUNNED)),
    effect!(dispellable_debuff, MAGNATAUR_HORN_TOSS_SLOW).with_stat(stats::horn_toss_slow),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, MAGNATAUR_RP_STUN)
            .with_states(crate::StateRow::always(crate::State::STUNNED))
    },
    effect!(fleeting, MAGNATAUR_RP_STATS)
        .with_stack_policy(crate::StackPolicy::Multiple)
        .with_stat(stats::reverse_polarity_stats),
];

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        SHOCKWAVE,
        EMPOWER,
        SKEWER,
        HORN_TOSS,
        REVERSE_POLARITY,
        SOLID_CORE
    ],
    SOLID_CORE,
    None,
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
