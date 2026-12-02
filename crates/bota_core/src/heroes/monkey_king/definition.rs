unit!(450);

abilities!(
    BOUNDLESS_STRIKE.with_alt_cast(true),
    TREE_DANCE,
    PRIMAL_SPRING.with_hidden(false),
    PRIMAL_SPRING_EARLY
        .with_hidden(false)
        .with_immediate(true)
        .with_ignores_channel(true),
    JINGU_MASTERY,
    MISCHIEF.with_immediate(true),
    UNTRANSFORM.with_hidden(false).with_immediate(true),
    WUKONGS_COMMAND.with_cast_range(CastRange::Value(
        &data::MONKEY_KING_WUKONGS_COMMAND_V.cast_range,
    )),
    TRANSFIGURATION.with_hidden(false),
);

pub const ABILITIES: &[AbilityDef] = &[
    BOUNDLESS_STRIKE,
    TREE_DANCE,
    PRIMAL_SPRING,
    PRIMAL_SPRING_EARLY,
    JINGU_MASTERY,
    MISCHIEF,
    UNTRANSFORM,
    WUKONGS_COMMAND,
    TRANSFIGURATION,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, BOUNDLESS_STRIKE_STUN)
    },
    effect!(buff, TREE_DANCE_PERCH),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, TREE_DANCE_UNPERCHED_STUN)
    },
    effect!(dispellable_debuff, PRIMAL_SPRING_SLOW),
    EffectDef {
        per_source: true,
        ..effect!(debuff, JINGU_MASTERY_COUNTER)
    },
    effect!(fleeting, JINGU_MASTERY_BUFF),
    effect!(buff, MISCHIEF_TRANSFORM),
    effect!(buff, WUKONGS_COMMAND_BUFF),
    effect!(buff, WUKONGS_COMMAND_SOLDIER),
];

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        BOUNDLESS_STRIKE,
        TREE_DANCE,
        PRIMAL_SPRING,
        JINGU_MASTERY,
        MISCHIEF,
        WUKONGS_COMMAND,
        PRIMAL_SPRING_EARLY,
        UNTRANSFORM,
    ],
    MISCHIEF,
    None
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
