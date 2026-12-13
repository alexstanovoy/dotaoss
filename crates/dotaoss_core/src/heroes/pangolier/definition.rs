unit!(670);

/// Its reach is the dash range the world reads with the caster's talents, not a script table.
pub const SWASHBUCKLE: AbilityDef = AbilityDef {
    aim: dotaoss_proto::Aim::Vector,
    cast_range: crate::CastRange::Base,
    ..ability_from_data(AbilityId::SWASHBUCKLE, &data::PANGOLIER_SWASHBUCKLE)
};

abilities!(
    SHIELD_CRASH,
    LUCKY_SHOT,
    ROLLUP.with_shard(true).with_hidden(false),
    GYROSHELL,
    GYROSHELL_STOP
        .with_hidden(false)
        .with_ultimate(true)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
    ROLLUP_STOP
        .with_shard(true)
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileEffect(dotaoss_proto::EffectId::ROLLUP))
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
    FORTUNE_FAVORS_THE_BOLD,
);

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        SWASHBUCKLE,
        SHIELD_CRASH,
        LUCKY_SHOT,
        ROLLUP,
        GYROSHELL,
        FORTUNE_FAVORS_THE_BOLD
    ],
    FORTUNE_FAVORS_THE_BOLD,
    None,
);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, SWASHBUCKLE_SLOW).with_stat(stats::swashbuckle_slow),
    effect!(buff, SHIELD_CRASH_JUMP).with_states(crate::StateRow::always(
        crate::State::FLYING_MOVEMENT
            .union(crate::State::PHASED)
            .union(crate::State::STUNNED),
    )),
    EffectDef {
        dispellable: true,
        strong_dispellable: true,
        ..effect!(buff, SHIELD_CRASH_BUFF)
    },
    effect!(dispellable_debuff, LUCKY_SHOT).with_stat(stats::lucky_shot),
    effect!(buff, GYROSHELL)
        .with_stat(stats::gyroshell)
        .with_states(crate::StateRow::always(
            crate::State::DEBUFF_IMMUNE
                .union(crate::State::MAGIC_IMMUNE)
                .union(crate::State::PHASED)
                .union(crate::State::DISARMED),
        )),
    EffectDef {
        strong_dispellable: true,
        per_source: true,
        ..effect!(debuff, GYROSHELL_STUNNED)
            .with_states(crate::StateRow::always(crate::State::STUNNED))
    },
    effect!(buff, ROLLUP)
        .with_stat(stats::rollup)
        .with_states(crate::StateRow::always(
            crate::State::DEBUFF_IMMUNE
                .union(crate::State::MAGIC_IMMUNE)
                .union(crate::State::DISARMED)
                .union(crate::State::PHASED),
        )),
    effect!(debuff, FORTUNE_FAVORS_THE_BOLD),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
