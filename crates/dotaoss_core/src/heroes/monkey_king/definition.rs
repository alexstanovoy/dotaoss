use crate::{State, StateRow};

unit!(450);

abilities!(
    BOUNDLESS_STRIKE.with_behavior_flags(crate::Behavior::ALT_CASTABLE),
    TREE_DANCE,
    PRIMAL_SPRING.with_hidden(false),
    PRIMAL_SPRING_EARLY
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
    JINGU_MASTERY,
    MISCHIEF.with_behavior_flags(crate::Behavior::IMMEDIATE),
    UNTRANSFORM
        .with_hidden(false)
        .with_granted_at(1)
        .with_behavior_flags(crate::Behavior::IMMEDIATE),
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
        ..effect!(debuff, BOUNDLESS_STRIKE_STUN).with_states(StateRow::always(State::STUNNED))
    },
    effect!(buff, TREE_DANCE_PERCH).with_states(StateRow::always(
        State::FLYING_MOVEMENT
            .union(State::FLYING_VISION)
            .union(State::PHASED)
            .union(State::DISARMED),
    )),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, TREE_DANCE_UNPERCHED_STUN).with_states(StateRow::always(State::STUNNED))
    },
    effect!(dispellable_debuff, PRIMAL_SPRING_SLOW).with_stat(stats::primal_spring_slow),
    EffectDef {
        per_source: true,
        ..effect!(debuff, JINGU_MASTERY_COUNTER)
    },
    effect!(fleeting, JINGU_MASTERY_BUFF).with_stat(stats::jingu_mastery_buff),
    effect!(buff, MISCHIEF_TRANSFORM).with_stat(stats::mischief_transform),
    effect!(buff, WUKONGS_COMMAND_BUFF).with_stat(stats::wukongs_command_buff),
    effect!(buff, WUKONGS_COMMAND_SOLDIER).with_states(StateRow::always(
        State::INVULNERABLE
            .union(State::DISARMED)
            .union(State::SILENCED)
            .union(State::MUTED)
            .union(State::ROOTED),
    )),
    effect!(buff, TRANSFIGURATION_HIDDEN).with_states(StateRow::always(
        State::INVULNERABLE
            .union(State::DISARMED)
            .union(State::SILENCED)
            .union(State::MUTED)
            .union(State::ROOTED),
    )),
];

/// Dota 7.42a: a soldier of Wukong's Command that has taken its place starts its first swing about
/// 11 ticks later.
pub const SOLDIER_READY_TIME: crate::Ms = crate::Ms(350);

/// Dota 7.42a: the soldiers of the second and the third ring stand this far inside its radius.
pub const OUTER_RING_INSET: i32 = 25;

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
