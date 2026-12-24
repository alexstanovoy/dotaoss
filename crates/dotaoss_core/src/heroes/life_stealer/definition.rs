unit!(440);

/// How often the health of an infested creep drains, from the moment it is infested; the script
/// gives the share of a second alone.
pub const INFEST_DRAIN_PERIOD: Period = Period::of_millis::<100>();

abilities!(
    imported,
    OPEN_WOUNDS
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::LIFE_STEALER_OPEN_WOUNDS.cast_range)),
    INFEST.with_reflect(crate::ReflectPolicy::BlockOnly)
        .with_targets(TargetFilter::HEROES_AND_BASIC)
        .with_at_an_enemy(false)
        .with_cast_range(CastRange::Value(
            &data::LIFE_STEALER_INFEST_V.ability_cast_range,
        )),
    CONSUME
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileAnyEffect(&[
            dotaoss_proto::EffectId::INFEST,
            dotaoss_proto::EffectId::INFEST_EFFECT,
        ]))
        .with_cast_while_stunned(true)
        .with_behavior_flags(crate::Behavior::IGNORE_SILENCE),
);

pub const ABILITIES: &[AbilityDef] = &[RAGE, OPEN_WOUNDS, FEAST, INFEST, CONSUME, GHOUL_FRENZY];

pub const EFFECTS: &[EffectDef] = &[
    effect!(buff, RAGE)
        .with_stat(stats::rage)
        .with_states(crate::StateRow::always(
            crate::State::DEBUFF_IMMUNE.union(crate::State::MAGIC_IMMUNE),
        )),
    effect!(dispellable_debuff, OPEN_WOUNDS).with_stat(stats::open_wounds),
    effect!(gathered, FEAST),
    effect!(buff, INFEST)
        .with_stat(stats::infest)
        .with_states(crate::StateRow::always(
            crate::State::INVULNERABLE
                .union(crate::State::ROOTED)
                .union(crate::State::ETHEREAL)
                .union(crate::State::OUT_OF_GAME)
                .union(crate::State::HIDDEN_BODY)
                .union(crate::State::CONCEALED)
                .union(crate::State::TRUESIGHT_IMMUNE)
                .union(crate::State::PHASED),
        )),
    EffectDef {
        audience: crate::EffectAudience::WearerOrCasterSide,
        ..effect!(buff, INFEST_EFFECT).with_stat(stats::infest_effect)
    },
    effect!(crate::effect::debuff, INFEST_DOT).with_immunity(crate::ImmunityPolicy::HeldOff),
];

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [RAGE, OPEN_WOUNDS, FEAST, INFEST, CONSUME, GHOUL_FRENZY],
    GHOUL_FRENZY,
    None,
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
