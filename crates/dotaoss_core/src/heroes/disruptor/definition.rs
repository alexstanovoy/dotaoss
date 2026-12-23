unit!(500);

abilities!(
    imported,
    THUNDER_STRIKE.with_block(BlockTiming::Cast),
    GLIMPSE
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::DISRUPTOR_GLIMPSE.cast_range)),
    KINETIC_FENCE.with_shard(true).with_hidden(false),
);

/// How many of Static Storm's pulses make up the second its `damage_max` is dealt over. The pulses
/// come 0.3 s apart, yet each deals a quarter of it, not three tenths (Dota 7.42a, build 7029).
pub const STATIC_STORM_PULSES_PER_SECOND: i64 = 4;

/// Room for the Thunder Strikes that go on where their targets fell. One lasts some twelve seconds,
/// about as long as the spell's cooldown, so ten casters with every Refresher do not fill it.
pub const MAX_THUNDER_STRIKES_ON_CORPSES: usize = 64;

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
