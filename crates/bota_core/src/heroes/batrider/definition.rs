unit!(540);

pub const STICKY_NAPALM: AbilityDef = AbilityDef {
    ignores_cast_angle: true,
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
    },
    effect!(dispellable_debuff, SMOLDERING_RESIN),
    effect!(dispellable_debuff, FLAMEBREAK_BURN),
    effect!(buff, FIREFLY),
    EffectDef {
        per_source: true,
        strong_dispellable: true,
        ..effect!(debuff, FLAMING_LASSO)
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
