data_refs!(
    ONSLAUGHT_DATA = PRIMAL_BEAST_ONSLAUGHT,
    TRAMPLE_DATA = PRIMAL_BEAST_TRAMPLE,
    UPROAR_DATA = PRIMAL_BEAST_UPROAR,
    ROCK_THROW_DATA = PRIMAL_BEAST_ROCK_THROW,
    ONSLAUGHT_RELEASE_DATA = PRIMAL_BEAST_ONSLAUGHT_RELEASE,
    PULVERIZE_DATA = PRIMAL_BEAST_PULVERIZE,
    COLOSSAL_DATA = PRIMAL_BEAST_COLOSSAL,
);

unit!(500);

pub const ONSLAUGHT: AbilityDef =
    ability_from_data(AbilityId::ONSLAUGHT, ONSLAUGHT_DATA).with_range(0);

pub const TRAMPLE: AbilityDef = ability_from_data(AbilityId::TRAMPLE, TRAMPLE_DATA);

pub const UPROAR: AbilityDef = ability_from_data(AbilityId::UPROAR, UPROAR_DATA);

pub const ROCK_THROW: AbilityDef = ability_from_data(AbilityId::ROCK_THROW, ROCK_THROW_DATA)
    .with_shard(true)
    .with_hidden(false);

pub const ONSLAUGHT_RELEASE: AbilityDef =
    ability_from_data(AbilityId::ONSLAUGHT_RELEASE, ONSLAUGHT_RELEASE_DATA)
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileAnyEffect(&[
            dotaoss_proto::EffectId::ONSLAUGHT_WINDUP,
            dotaoss_proto::EffectId::ONSLAUGHT_RUSH,
        ]))
        .with_range(0);

pub const PULVERIZE: AbilityDef = AbilityDef {
    resisted_channel: true,
    ..ability_from_data(AbilityId::PULVERIZE, PULVERIZE_DATA).with_block(BlockTiming::Cast)
};

pub const COLOSSAL: AbilityDef = ability_from_data(AbilityId::COLOSSAL, COLOSSAL_DATA);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::ONSLAUGHT,
    AbilityId::TRAMPLE,
    AbilityId::UPROAR,
    AbilityId::ROCK_THROW,
    AbilityId::ONSLAUGHT_RELEASE,
    AbilityId::PULVERIZE,
    AbilityId::COLOSSAL,
];

const ABILITIES: &[AbilityDef] = &[
    ONSLAUGHT,
    TRAMPLE,
    UPROAR,
    ROCK_THROW,
    ONSLAUGHT_RELEASE,
    PULVERIZE,
    COLOSSAL,
];

const EFFECTS: &[EffectDef] = &[
    effect!(buff, ONSLAUGHT_WINDUP).with_states(crate::StateRow::always(
        crate::State::DISARMED.union(crate::State::PHASED),
    )),
    effect!(buff, ONSLAUGHT_RUSH).with_states(crate::StateRow::always(
        crate::State::DISARMED.union(crate::State::PHASED),
    )),
    effect!(buff, TRAMPLE)
        .with_stat(stats::trample)
        .with_states(crate::StateRow::always(
            crate::State::DISARMED.union(crate::State::PHASED),
        )),
    effect!(buff, UPROAR_STACKS),
    effect!(buff, UPROAR_ROAR).with_stat(stats::uproar_roar),
    effect!(dispellable_debuff, UPROAR_SLOW).with_stat(stats::uproar_slow),
    effect!(dispellable_debuff, UPROAR_BREAK)
        .with_states(crate::StateRow::always(crate::State::BROKEN)),
    effect!(buff, PULVERIZE_SELF),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, PULVERIZE_TARGET)
    }
    .with_states(crate::StateRow::always(crate::State::STUNNED)),
    effect!(buff, COLOSSAL),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, COLOSSAL, None),
    ABILITIES,
    EFFECTS
);
