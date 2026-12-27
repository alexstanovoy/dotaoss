pub const ANCIENT_APPARITION: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_ANCIENT_APPARITION,
    600,
);
pub const COLD_FEET: AbilityDef = ability_from_data(
        AbilityId::COLD_FEET,
        &data::ANCIENT_APPARITION_COLD_FEET,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(data::ANCIENT_APPARITION_COLD_FEET.cast_range));
pub const ICE_VORTEX: AbilityDef = ability_from_data(
    AbilityId::ICE_VORTEX,
    &data::ANCIENT_APPARITION_ICE_VORTEX,
);
pub const CHILLING_TOUCH: AbilityDef = ability_from_data(
        AbilityId::CHILLING_TOUCH,
        &data::ANCIENT_APPARITION_CHILLING_TOUCH,
    )
    .with_attack_windup();
pub const BONE_CHILL: AbilityDef = ability_from_data(
    AbilityId::BONE_CHILL,
    &data::ANCIENT_APPARITION_BONE_CHILL,
);
pub const ICE_BLAST: AbilityDef = ability_from_data(
    AbilityId::ICE_BLAST,
    &data::ANCIENT_APPARITION_ICE_BLAST,
);
pub const ICE_BLAST_RELEASE: AbilityDef = ability_from_data(
        AbilityId::ICE_BLAST_RELEASE,
        &data::ANCIENT_APPARITION_ICE_BLAST_RELEASE,
    )
    .with_hidden(false)
    .with_bar(crate::BarRule::WhileCompanionReady)
    .with_procs_magic_stick(false);
pub const ABILITIES: &[AbilityDef] = &[
    COLD_FEET,
    ICE_VORTEX,
    CHILLING_TOUCH,
    ICE_BLAST,
    ICE_BLAST_RELEASE,
    BONE_CHILL,
];
pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::BONE_CHILL_DEBUFF.0, "modifier_ancient_apparition_bone_chill_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::bone_chill),
    dispellable_debuff(EffectId::COLD_FEET.0, "modifier_cold_feet", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::cold_feet),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::COLD_FEET_FREEZE.0, "modifier_ancientapparition_coldfeet_freeze", crate::EffectPolicy {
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
    debuff(EffectId::ICE_VORTEX.0, "modifier_ice_vortex", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::ice_vortex),
    dispellable_debuff(EffectId::CHILLING_TOUCH_SLOW.0, "modifier_chilling_touch_super_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::chilling_touch_slow),
    debuff(EffectId::ICE_BLAST.0, "modifier_ice_blast", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::Pierces,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ANCIENT_APPARITION,
    key: data::NPC_DOTA_HERO_ANCIENT_APPARITION.key,
    unit: &ANCIENT_APPARITION,
    abilities: &[
        AbilityId::COLD_FEET,
        AbilityId::ICE_VORTEX,
        AbilityId::CHILLING_TOUCH,
        AbilityId::ICE_BLAST,
        AbilityId::ICE_BLAST_RELEASE,
        AbilityId::BONE_CHILL,
    ],
    innate: Some(AbilityId::BONE_CHILL),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ANCIENT_APPARITION,
    ability_data: data::ABILITY_ROWS,
};
