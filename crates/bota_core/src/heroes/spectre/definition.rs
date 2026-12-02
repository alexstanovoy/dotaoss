unit!(700);

abilities!(
    SPECTRAL_DAGGER
        .with_behavior_flags(crate::Behavior::UNIT_TARGET)
        .with_block(BlockTiming::Impact),
    SHADOW_STEP.with_block(BlockTiming::Cast),
    DISPERSION.with_passive(false).with_behavior_flags(crate::Behavior::IMMEDIATE),
    REALITY.with_hidden(false).with_behavior_flags(crate::Behavior::IMMEDIATE),
    HAUNT,
    DESOLATE,
);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        SPECTRAL_DAGGER,
        SHADOW_STEP,
        DISPERSION,
        REALITY,
        HAUNT,
        DESOLATE
    ],
    DESOLATE,
    None,
);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, SPECTRAL_DAGGER_TRACK),
    effect!(dispellable_debuff, SPECTRAL_DAGGER_PATH),
    effect!(buff, SPECTRAL_DAGGER_HASTE),
    effect!(crate::effect::hidden, SPECTRAL_DAGGER_FREE_PATHING),
    effect!(buff, DISPERSION_BOOST),
    effect!(dispellable_debuff, HAUNT_FEAR),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
