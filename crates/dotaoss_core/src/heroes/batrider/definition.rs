unit!(540);

pub const STICKY_NAPALM: AbilityDef = AbilityDef {
    behavior: (ability_from_data(AbilityId::STICKY_NAPALM, &data::BATRIDER_STICKY_NAPALM)).behavior.and(crate::Behavior::IGNORE_CAST_ANGLE),
    ..ability_from_data(AbilityId::STICKY_NAPALM, &data::BATRIDER_STICKY_NAPALM)
};
abilities!(
    FLAMEBREAK,
    FIREFLY,
    SMOLDERING_RESIN,
    FLAMING_LASSO.with_block(BlockTiming::Cast),
);

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        STICKY_NAPALM,
        FLAMEBREAK,
        FIREFLY,
        SMOLDERING_RESIN,
        FLAMING_LASSO
    ],
    SMOLDERING_RESIN,
    None,
);

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, STICKY_NAPALM)
    }
    .with_stat(stats::sticky_napalm)
    .with_fixed_duration(),
    effect!(crate::effect::debuff, SMOLDERING_RESIN)
        .with_stack_policy(crate::StackPolicy::Multiple),
    effect!(dispellable_debuff, FLAMEBREAK_BURN).with_stat(stats::flamebreak_burn),
    effect!(buff, FIREFLY).with_stat(stats::firefly),
    EffectDef {
        per_source: true,
        strong_dispellable: true,
        ..effect!(strong_debuff, FLAMING_LASSO)
    },
    effect!(buff, FLAMING_LASSO_SELF),
];

hero_entry!(
    HERO_DEF,
    &[
        STICKY_NAPALM,
        FLAMEBREAK,
        FIREFLY,
        SMOLDERING_RESIN,
        FLAMING_LASSO,
        AbilityDef {
            passive: true,
            ..ability_from_data(
                AbilityId::STICKY_NAPALM_APPLICATION_DAMAGE,
                &data::BATRIDER_STICKY_NAPALM_APPLICATION_DAMAGE,
            )
        },
    ],
    EFFECTS,
);
