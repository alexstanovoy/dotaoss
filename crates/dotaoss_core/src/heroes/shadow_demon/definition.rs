pub const SHADOW_DEMON: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_SHADOW_DEMON,
    500,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SHADOW_DEMON,
    key: data::NPC_DOTA_HERO_SHADOW_DEMON.key,
    unit: &SHADOW_DEMON,
    abilities: &[
        AbilityId::DISRUPTION,
        AbilityId::DISSEMINATE,
        AbilityId::SHADOW_POISON,
        AbilityId::SHADOW_POISON_RELEASE,
        AbilityId::DEMONIC_CLEANSE,
        AbilityId::DEMONIC_PURGE,
        AbilityId::SHADOW_DEMON_MENACE,
    ],
    innate: Some(AbilityId::SHADOW_DEMON_MENACE),
    talents: None,
};
pub const DISRUPTION: AbilityDef = ability_from_data(
        AbilityId::DISRUPTION,
        &data::SHADOW_DEMON_DISRUPTION,
    )
    .with_block(BlockTiming::Cast)
    .with_targets(TargetFilter::of(&[UnitKind::Hero], true));
pub const DISSEMINATE: AbilityDef = ability_from_data(
        AbilityId::DISSEMINATE,
        &data::SHADOW_DEMON_DISSEMINATE,
    )
    .with_block(BlockTiming::Cast)
    .with_targets(TargetFilter::HEROES_AND_BASIC)
    .with_cast_range(CastRange::Levels(data::SHADOW_DEMON_DISSEMINATE.cast_range));
pub const SHADOW_POISON: AbilityDef = ability_from_data(
        AbilityId::SHADOW_POISON,
        &data::SHADOW_DEMON_SHADOW_POISON,
    )
    .with_behavior_flags(crate::Behavior::ALT_CASTABLE);
pub const SHADOW_POISON_RELEASE: AbilityDef = ability_from_data(
        AbilityId::SHADOW_POISON_RELEASE,
        &data::SHADOW_DEMON_SHADOW_POISON_RELEASE,
    )
    .with_hidden(false);
pub const DEMONIC_CLEANSE: AbilityDef = ability_from_data(
        AbilityId::DEMONIC_CLEANSE,
        &data::SHADOW_DEMON_DEMONIC_CLEANSE,
    )
    .with_max_level(data::SHADOW_DEMON_DEMONIC_PURGE.max_level)
    .with_shard(true)
    .with_hidden(false)
    .with_targets(TargetFilter::HEROES_AND_BASIC);
pub const DEMONIC_PURGE: AbilityDef = ability_from_data(
        AbilityId::DEMONIC_PURGE,
        &data::SHADOW_DEMON_DEMONIC_PURGE,
    )
    .with_block(BlockTiming::Cast);
pub const SHADOW_DEMON_MENACE: AbilityDef = ability_from_data(
    AbilityId::SHADOW_DEMON_MENACE,
    &data::SHADOW_DEMON_MENACE,
);
pub const ABILITIES: &[AbilityDef] = &[
    DISRUPTION,
    DISSEMINATE,
    SHADOW_POISON,
    SHADOW_POISON_RELEASE,
    DEMONIC_CLEANSE,
    DEMONIC_PURGE,
    SHADOW_DEMON_MENACE,
];
pub const EFFECTS: &[EffectDef] = &[
    debuff(EffectId::SHADOW_DEMON_DISRUPTION.0, "modifier_shadow_demon_disruption", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::SHADOW_DEMON_DISSEMINATE.0, "modifier_shadow_demon_disseminate", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::SHADOW_DEMON_SHADOW_POISON.0, "modifier_shadow_demon_shadow_poison", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::SHADOW_DEMON_DEMONIC_CLEANSE.0, "modifier_shadow_demon_demonic_cleanse", crate::EffectPolicy {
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
    dynamic_allegiance: true,
    ..debuff(EffectId::SHADOW_DEMON_PURGE_SLOW.0, "modifier_shadow_demon_purge_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::purge_slow),
    dispellable_debuff(EffectId::SHADOW_DEMON_MENACE.0, "modifier_shadow_demon_menace_crushed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::menace),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SHADOW_DEMON,
    ability_data: data::ABILITY_ROWS,
};
