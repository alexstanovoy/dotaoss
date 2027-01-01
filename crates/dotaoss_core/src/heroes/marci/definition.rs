pub const MARCI: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_MARCI, 500);
pub const MARCI_DISPOSE: AbilityDef = ability_from_data(
        AbilityId::MARCI_DISPOSE,
        &data::MARCI_GRAPPLE,
    )
    .with_targets(MARCI_REBOUND.targets)
    .with_at_an_enemy(false)
    .with_block(BlockTiming::Cast);
pub const MARCI_REBOUND: AbilityDef = ability_from_data(
        AbilityId::MARCI_REBOUND,
        &data::MARCI_COMPANION_RUN,
    )
    .with_aim(dotaoss_proto::Aim::Vector)
    .with_at_an_enemy(false)
    .with_behavior_flags(crate::Behavior::ALT_CASTABLE)
    .with_cast_range(CastRange::Value(&data::MARCI_COMPANION_RUN_V.ability_cast_range));
pub const MARCI_BODYGUARD: AbilityDef = ability_from_data(
        AbilityId::MARCI_BODYGUARD,
        &data::MARCI_BODYGUARD,
    )
    .with_at_an_enemy(false)
    .with_target_flags(crate::TargetFlags::NOT_ILLUSIONS);
pub const MARCI_SPECIAL_DELIVERY: AbilityDef = ability_from_data(
        AbilityId::MARCI_SPECIAL_DELIVERY,
        &data::MARCI_SPECIAL_DELIVERY,
    )
    .with_max_level(1)
    .with_granted_at(1);
pub const MARCI_UNLEASH: AbilityDef = ability_from_data(
    AbilityId::MARCI_UNLEASH,
    &data::MARCI_UNLEASH,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::MARCI,
    key: "npc_dota_hero_marci",
    unit: &MARCI,
    abilities: &[
        AbilityId::MARCI_DISPOSE,
        AbilityId::MARCI_REBOUND,
        AbilityId::MARCI_BODYGUARD,
        AbilityId::MARCI_SPECIAL_DELIVERY,
        AbilityId::MARCI_UNLEASH,
    ],
    innate: Some(AbilityId::MARCI_SPECIAL_DELIVERY),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    debuff(EffectId::MARCI_DISPOSE_MOTION.0, "modifier_marci_grapple_victim_motion", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::MARCI_DISPOSE_SLOW.0, "modifier_marci_dispose_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::dispose_slow),
    fleeting(EffectId::MARCI_REBOUND_SPEED.0, "modifier_marci_companion_run_ally_movespeed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::rebound_speed),
    fleeting(EffectId::MARCI_BODYGUARDED.0, "modifier_marci_bodyguarded", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::bodyguarded).with_stats_read_source(),
    fleeting(EffectId::MARCI_BODYGUARD_BARRIER.0, "modifier_marci_bodyguard_barrier", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::MARCI_UNLEASH.0, "modifier_marci_unleash", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::unleash),
    buff(EffectId::MARCI_UNLEASH_FLURRY.0, "modifier_marci_unleash_flurry", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::unleash_flurry),
    buff(EffectId::MARCI_UNLEASH_FLURRY_CD.0, "modifier_marci_unleash_flurry_cooldown", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::MARCI_UNLEASH_PULSE_DEBUFF.0, "modifier_marci_unleash_flurry_pulse_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::unleash_pulse_debuff),
    dispellable_debuff(EffectId::MARCI_UNLEASH_PULSE_SILENCE.0, "modifier_marci_unleash_pulse_silence", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::SILENCED)),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        MARCI_DISPOSE,
        MARCI_REBOUND,
        MARCI_BODYGUARD,
        MARCI_SPECIAL_DELIVERY,
        MARCI_UNLEASH,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_MARCI,
    ability_data: data::ABILITY_ROWS,
};
