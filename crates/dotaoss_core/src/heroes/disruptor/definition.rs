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
    effect!(dispellable_debuff, THUNDER_STRIKE)
        .with_caster_sight(260, false)
        .with_fixed_duration(),
    effect!(dispellable_debuff, THUNDER_STRIKE_SLOW).with_stat(stats::thunder_strike_slow),
    effect!(debuff, STATIC_STORM),
    EffectDef {
        hidden: true,
        harmful: false,
        stack: crate::StackPolicy::LockoutFamily(1),
        ..effect!(debuff, DISRUPTOR_REPULSION_TOUCH_LOCKOUT)
    },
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
