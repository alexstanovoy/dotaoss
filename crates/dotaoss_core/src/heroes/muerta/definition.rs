unit!(350);

abilities!(
    imported,
    DEAD_SHOT
        .with_block(BlockTiming::Impact)
        .with_cast_range(CastRange::Value(
            &data::MUERTA_DEAD_SHOT_V.ability_cast_range,
        )),
    SPECTRAL_SLUG
        .with_shard(true)
        .with_hidden(false)
        .with_block(BlockTiming::Impact),
);

pub const ABILITIES: &[AbilityDef] = &[
    DEAD_SHOT,
    THE_CALLING,
    GUNSLINGER,
    SPECTRAL_SLUG,
    PIERCE_THE_VEIL,
    SUPERNATURAL,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, DEAD_SHOT_SLOW).with_stat(stats::dead_shot_slow),
    effect!(dispellable_debuff, DEAD_SHOT_FEAR),
    effect!(debuff, THE_CALLING_SLOW).with_stat(stats::the_calling_slow),
    effect!(dispellable_debuff, THE_CALLING_SILENCE),
    effect!(dispellable_debuff, SPECTRAL_SLUG_ETHEREAL).with_stat(stats::spectral_slug_ethereal),
    effect!(buff, PIERCE_THE_VEIL).with_stat(stats::pierce_the_veil),
    effect!(gathered, SUPERNATURAL_STACKS).with_stat(stats::supernatural_stacks),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, SUPERNATURAL, None,);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
