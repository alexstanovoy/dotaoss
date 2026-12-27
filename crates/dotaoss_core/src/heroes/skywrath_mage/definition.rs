pub const SKYWRATH_MAGE: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_SKYWRATH_MAGE,
    780,
);
pub const ARCANE_BOLT: AbilityDef = ability_from_data(
        AbilityId::ARCANE_BOLT,
        &data::SKYWRATH_MAGE_ARCANE_BOLT,
    )
    .with_block(BlockTiming::Impact)
    .with_cast_range(
        CastRange::Value(&data::SKYWRATH_MAGE_ARCANE_BOLT_V.ability_cast_range),
    );
pub const CONCUSSIVE_SHOT: AbilityDef = ability_from_data(
    AbilityId::CONCUSSIVE_SHOT,
    &data::SKYWRATH_MAGE_CONCUSSIVE_SHOT,
);
pub const ANCIENT_SEAL: AbilityDef = ability_from_data(
        AbilityId::ANCIENT_SEAL,
        &data::SKYWRATH_MAGE_ANCIENT_SEAL,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::EddaLevels(data::SKYWRATH_MAGE_ANCIENT_SEAL.cast_range));
pub const SHIELD_OF_THE_SCION: AbilityDef = ability_from_data(
    AbilityId::SHIELD_OF_THE_SCION,
    &data::SKYWRATH_MAGE_SHIELD_OF_THE_SCION,
);
pub const MYSTIC_FLARE: AbilityDef = ability_from_data(
    AbilityId::MYSTIC_FLARE,
    &data::SKYWRATH_MAGE_MYSTIC_FLARE,
);
pub const ABILITIES: &[AbilityDef] = &[
    ARCANE_BOLT,
    CONCUSSIVE_SHOT,
    ANCIENT_SEAL,
    SHIELD_OF_THE_SCION,
    MYSTIC_FLARE,
];
pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::CONCUSSIVE_SHOT_SLOW.0, "modifier_skywrath_mage_concussive_shot_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::concussive_shot_slow),
    dispellable_debuff(EffectId::ANCIENT_SEAL.0, "modifier_skywrath_mage_ancient_seal", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::ancient_seal),
    fleeting(EffectId::SHIELD_OF_THE_SCION_BARRIER.0, "modifier_skywrath_mage_shield_barrier", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::SHIELD_OF_THE_SCION_STACK.0, "modifier_skywrath_mage_shard_bonus_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::shield_of_the_scion_stack),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SKYWRATH_MAGE,
    key: "npc_dota_hero_skywrath_mage",
    unit: &SKYWRATH_MAGE,
    abilities: &[
        AbilityId::ARCANE_BOLT,
        AbilityId::CONCUSSIVE_SHOT,
        AbilityId::ANCIENT_SEAL,
        AbilityId::SHIELD_OF_THE_SCION,
        AbilityId::MYSTIC_FLARE,
    ],
    innate: Some(AbilityId::SHIELD_OF_THE_SCION),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SKYWRATH_MAGE,
    ability_data: data::ABILITY_ROWS,
};
