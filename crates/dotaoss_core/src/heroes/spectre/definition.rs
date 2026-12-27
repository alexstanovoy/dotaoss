pub const SPECTRE: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_SPECTRE, 700);
pub const SPECTRAL_DAGGER: AbilityDef = ability_from_data(
        AbilityId::SPECTRAL_DAGGER,
        &data::SPECTRE_SPECTRAL_DAGGER,
    )
    .with_behavior_flags(crate::Behavior::UNIT_TARGET)
    .with_block(BlockTiming::Impact);
pub const SHADOW_STEP: AbilityDef = ability_from_data(
        AbilityId::SHADOW_STEP,
        &data::SPECTRE_SHADOW_STEP,
    )
    .with_block(BlockTiming::Cast);
pub const DISPERSION: AbilityDef = ability_from_data(
        AbilityId::DISPERSION,
        &data::SPECTRE_DISPERSION,
    )
    .with_passive(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE);
pub const REALITY: AbilityDef = ability_from_data(
        AbilityId::REALITY,
        &data::SPECTRE_REALITY,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE);
pub const HAUNT: AbilityDef = ability_from_data(AbilityId::HAUNT, &data::SPECTRE_HAUNT);
pub const DESOLATE: AbilityDef = ability_from_data(
    AbilityId::DESOLATE,
    &data::SPECTRE_DESOLATE,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SPECTRE,
    key: data::NPC_DOTA_HERO_SPECTRE.key,
    unit: &SPECTRE,
    abilities: &[
        AbilityId::SPECTRAL_DAGGER,
        AbilityId::SHADOW_STEP,
        AbilityId::DISPERSION,
        AbilityId::REALITY,
        AbilityId::HAUNT,
        AbilityId::DESOLATE,
    ],
    innate: Some(AbilityId::DESOLATE),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::SPECTRAL_DAGGER_TRACK.0, "modifier_spectre_spectral_dagger", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::SPECTRAL_DAGGER_PATH.0, "modifier_spectre_spectral_dagger_in_path", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::spectral_dagger_path),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::SPECTRAL_DAGGER_HASTE.0, "modifier_spectre_spectral_dagger_haste", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::spectral_dagger_haste),
    crate::effect::hidden(EffectId::SPECTRAL_DAGGER_PATH_PHASED.0, "modifier_spectre_spectral_dagger_path_phased", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    crate::effect::hidden(EffectId::SHADOW_STEP_ILLUSION.0, "modifier_spectre_shadow_step_illusion", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::shadow_step_illusion),
    crate::effect::hidden(EffectId::HAUNT.0, "modifier_spectre_haunt", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    crate::effect::hidden(EffectId::REALITY.0, "modifier_spectre_reality", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::DISPERSION_BOOST.0, "modifier_spectre_dispersion_boost", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    dispellable_debuff(EffectId::HAUNT_FEAR.0, "modifier_spectre_haunt_fear", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::haunt_fear),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[SPECTRAL_DAGGER, SHADOW_STEP, DISPERSION, REALITY, HAUNT, DESOLATE],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SPECTRE,
    ability_data: data::ABILITY_ROWS,
};
