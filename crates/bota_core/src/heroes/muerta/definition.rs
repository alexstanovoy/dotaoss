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
    effect!(dispellable_debuff, DEAD_SHOT_SLOW),
    effect!(dispellable_debuff, DEAD_SHOT_FEAR),
    effect!(debuff, THE_CALLING_SLOW),
    effect!(dispellable_debuff, THE_CALLING_SILENCE),
    effect!(dispellable_debuff, SPECTRAL_SLUG_ETHEREAL),
    effect!(buff, PIERCE_THE_VEIL),
    effect!(gathered, SUPERNATURAL_STACKS),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, SUPERNATURAL, None,);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
