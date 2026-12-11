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
    effect!(dispellable_debuff, SPECTRAL_DAGGER_PATH).with_stat(stats::spectral_dagger_path),
    effect!(buff, SPECTRAL_DAGGER_HASTE).with_stat(stats::spectral_dagger_haste),
    effect!(crate::effect::hidden, SPECTRAL_DAGGER_FREE_PATHING)
        .with_stat(stats::spectral_dagger_free_pathing),
    effect!(buff, DISPERSION_BOOST),
    effect!(dispellable_debuff, HAUNT_FEAR).with_stat(stats::haunt_fear),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
