unit!(500);

abilities!(
    imported,
    THUNDER_STRIKE.with_block(BlockTiming::Cast),
    GLIMPSE
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::DISRUPTOR_GLIMPSE.cast_range)),
    KINETIC_FENCE.with_shard(true).with_hidden(false),
);

pub const ABILITIES: &[AbilityDef] = &[
    THUNDER_STRIKE,
    GLIMPSE,
    KINETIC_FIELD,
    KINETIC_FENCE,
    STATIC_STORM,
    ELECTROMAGNETIC_REPULSION,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, THUNDER_STRIKE),
    effect!(dispellable_debuff, THUNDER_STRIKE_SLOW),
    effect!(debuff, STATIC_STORM),
];

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        THUNDER_STRIKE,
        GLIMPSE,
        KINETIC_FIELD,
        KINETIC_FENCE,
        STATIC_STORM,
        ELECTROMAGNETIC_REPULSION,
    ],
    ELECTROMAGNETIC_REPULSION,
    None
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
