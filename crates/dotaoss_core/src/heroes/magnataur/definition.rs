pub const MAGNATAUR: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_MAGNATAUR, 840);
pub const SHOCKWAVE: AbilityDef = ability_from_data(
    AbilityId::SHOCKWAVE,
    &data::MAGNATAUR_SHOCKWAVE,
);
pub const EMPOWER: AbilityDef = ability_from_data(
    AbilityId::EMPOWER,
    &data::MAGNATAUR_EMPOWER,
);
pub const SKEWER: AbilityDef = ability_from_data(
    AbilityId::SKEWER,
    &data::MAGNATAUR_SKEWER,
);
pub const HORN_TOSS: AbilityDef = ability_from_data(
        AbilityId::HORN_TOSS,
        &data::MAGNATAUR_HORN_TOSS,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const REVERSE_POLARITY: AbilityDef = ability_from_data(
    AbilityId::REVERSE_POLARITY,
    &data::MAGNATAUR_REVERSE_POLARITY,
);
pub const SOLID_CORE: AbilityDef = ability_from_data(
    AbilityId::SOLID_CORE,
    &data::MAGNATAUR_SOLID_CORE,
);
pub const ABILITIES: &[AbilityDef] = &[
    SHOCKWAVE,
    EMPOWER,
    SKEWER,
    HORN_TOSS,
    REVERSE_POLARITY,
    SOLID_CORE,
];
pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::MAGNATAUR_SHOCKWAVE.0, "modifier_magnataur_shockwave", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::shockwave_slow),
    dispellable_debuff(EffectId::MAGNATAUR_SHOCKWAVE_PULL.0, "modifier_magnataur_shockwave_pull", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    fleeting(EffectId::MAGNATAUR_EMPOWER.0, "modifier_magnataur_empower", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::empower),
    debuff(EffectId::MAGNATAUR_SKEWER_IMPACT.0, "modifier_magnataur_skewer_impact", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::STUNNED)),
    dispellable_debuff(EffectId::MAGNATAUR_SKEWER_SLOW.0, "modifier_magnataur_skewer_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::skewer_slow),
    strong_debuff(EffectId::MAGNATAUR_HORN_TOSS.0, "modifier_magnataur_horn_toss", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::STUNNED)),
    dispellable_debuff(EffectId::MAGNATAUR_HORN_TOSS_SLOW.0, "modifier_magnataur_horn_toss_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::horn_toss_slow),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::MAGNATAUR_RP_STUN.0, "modifier_magnataur_reverse_polarity_stun", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(crate::StateRow::always(crate::State::STUNNED)),
    fleeting(EffectId::MAGNATAUR_RP_STATS.0, "modifier_magnataur_reverse_polarity_stats", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::reverse_polarity_stats),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::MAGNATAUR,
    key: "npc_dota_hero_magnataur",
    unit: &MAGNATAUR,
    abilities: &[
        AbilityId::SHOCKWAVE,
        AbilityId::EMPOWER,
        AbilityId::SKEWER,
        AbilityId::HORN_TOSS,
        AbilityId::REVERSE_POLARITY,
        AbilityId::SOLID_CORE,
    ],
    innate: Some(AbilityId::SOLID_CORE),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_MAGNATAUR,
    ability_data: data::ABILITY_ROWS,
};
