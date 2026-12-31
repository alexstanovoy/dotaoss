pub const ORACLE: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_ORACLE, 500);
pub const FORTUNES_END: AbilityDef = ability_from_data(
        AbilityId::FORTUNES_END,
        &data::ORACLE_FORTUNES_END,
    )
    .with_block(BlockTiming::Impact)
    .with_duration(data::ORACLE_FORTUNES_END.value("channel_time").at(0).secs().ticks())
    .with_targets(TargetFilter::HEROES_AND_BASIC);
pub const FATES_EDICT: AbilityDef = ability_from_data(
        AbilityId::FATES_EDICT,
        &data::ORACLE_FATES_EDICT,
    )
    .with_block(BlockTiming::Cast)
    .with_targets(TargetFilter::HEROES_AND_BASIC);
pub const PURIFYING_FLAMES: AbilityDef = ability_from_data(
        AbilityId::PURIFYING_FLAMES,
        &data::ORACLE_PURIFYING_FLAMES,
    )
    .with_block(BlockTiming::Cast)
    .with_targets(TargetFilter::HEROES_AND_BASIC);
pub const RAIN_OF_DESTINY: AbilityDef = ability_from_data(
        AbilityId::RAIN_OF_DESTINY,
        &data::ORACLE_RAIN_OF_DESTINY,
    )
    .with_shard(true)
    .with_hidden(false);
pub const DIVINERS_DECK: AbilityDef = ability_from_data(
        AbilityId::DIVINERS_DECK,
        &data::ORACLE_DIVINERS_DECK,
    )
    .with_scepter(true)
    .with_granted_at(1)
    .with_hidden(false);
pub const FALSE_PROMISE: AbilityDef = ability_from_data(
        AbilityId::FALSE_PROMISE,
        &data::ORACLE_FALSE_PROMISE,
    )
    .with_targets(TargetFilter::of(&[UnitKind::Hero], true))
    .with_cast_range(CastRange::Levels(data::ORACLE_FALSE_PROMISE.cast_range));
pub const PROGNOSTICATE: AbilityDef = ability_from_data(
        AbilityId::PROGNOSTICATE,
        &data::ORACLE_PROGNOSTICATE,
    )
    .with_granted_at(1);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ORACLE,
    key: data::NPC_DOTA_HERO_ORACLE.key,
    unit: &ORACLE,
    abilities: &[
        AbilityId::FORTUNES_END,
        AbilityId::FATES_EDICT,
        AbilityId::PURIFYING_FLAMES,
        AbilityId::RAIN_OF_DESTINY,
        AbilityId::DIVINERS_DECK,
        AbilityId::FALSE_PROMISE,
        AbilityId::PROGNOSTICATE,
    ],
    innate: Some(AbilityId::PROGNOSTICATE),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::ORACLE_FORTUNES_END.0, "modifier_oracle_fortunes_end_purge", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::ROOTED)),
    EffectDef {
    dynamic_allegiance: true,
    ..dispellable_debuff(EffectId::ORACLE_FATES_EDICT.0, "modifier_oracle_fates_edict", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::HeldOff,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::fates_edict).with_states(crate::StateRow::always(crate::State::DISARMED)),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::ORACLE_FATES_EDICT_RESISTANCE.0, "modifier_oracle_fates_edict_resistance", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::fates_edict).with_states(crate::StateRow::always(crate::State::DISARMED)),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::ORACLE_PURIFYING_FLAMES.0, "modifier_oracle_purifying_flames", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    EffectDef {
    dynamic_allegiance: true,
    ..debuff(EffectId::ORACLE_RAIN_OF_DESTINY.0, "modifier_oracle_rain_of_destiny", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::rain_of_destiny),
    buff(EffectId::ORACLE_FALSE_PROMISE.0, "modifier_oracle_false_promise_timer", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::false_promise),
    buff(EffectId::ORACLE_PROGNOSTICATE.0, "modifier_oracle_prognosticate", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::ORACLE_DECK_DEATH.0, "modifier_oracle_diviners_deck_death", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::deck_death),
    buff(EffectId::ORACLE_DECK_THE_FOOL.0, "modifier_oracle_diviners_deck_the_fool", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::ORACLE_DECK_THE_WORLD.0, "modifier_oracle_diviners_deck_the_world", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::deck_the_world),
    buff(EffectId::ORACLE_DECK_THE_LOVERS.0, "modifier_oracle_diviners_deck_the_lovers", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::deck_the_lovers),
    buff(EffectId::ORACLE_DECK_THE_TOWER.0, "modifier_oracle_diviners_deck_the_tower", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    EffectDef {
    audience: crate::EffectAudience::WearerSide,
    ..buff(EffectId::ORACLE_DECK_DEATH_NEXT.0, "modifier_oracle_diviners_deck_death_next", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    EffectDef {
    audience: crate::EffectAudience::WearerSide,
    ..buff(EffectId::ORACLE_DECK_THE_FOOL_NEXT.0, "modifier_oracle_diviners_deck_the_fool_next", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    EffectDef {
    audience: crate::EffectAudience::WearerSide,
    ..buff(EffectId::ORACLE_DECK_THE_WORLD_NEXT.0, "modifier_oracle_diviners_deck_the_world_next", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    EffectDef {
    audience: crate::EffectAudience::WearerSide,
    ..buff(EffectId::ORACLE_DECK_THE_LOVERS_NEXT.0, "modifier_oracle_diviners_deck_the_lovers_next", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    EffectDef {
    audience: crate::EffectAudience::WearerSide,
    ..buff(EffectId::ORACLE_DECK_THE_TOWER_NEXT.0, "modifier_oracle_diviners_deck_the_tower_next", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        FORTUNES_END,
        FATES_EDICT,
        PURIFYING_FLAMES,
        RAIN_OF_DESTINY,
        DIVINERS_DECK,
        FALSE_PROMISE,
        PROGNOSTICATE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ORACLE,
    ability_data: data::ABILITY_ROWS,
};
