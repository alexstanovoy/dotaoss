pub const DRAGON_SLAVE_DATA: &AbilityData = &data::LINA_DRAGON_SLAVE;
pub const LIGHT_STRIKE_ARRAY_DATA: &AbilityData = &data::LINA_LIGHT_STRIKE_ARRAY;
pub const FIERY_SOUL_DATA: &AbilityData = &data::LINA_FIERY_SOUL;
pub const FLAME_CLOAK_DATA: &AbilityData = &data::LINA_FLAME_CLOAK;
pub const SLOW_BURN_DATA: &AbilityData = &data::LINA_SLOW_BURN;
pub const LAGUNA_BLADE_DATA: &AbilityData = &data::LINA_LAGUNA_BLADE;
pub const LINA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_LINA, 780);
pub const DRAGON_SLAVE: AbilityDef = ability_from_data(
    AbilityId::DRAGON_SLAVE,
    &data::LINA_DRAGON_SLAVE,
);
pub const LIGHT_STRIKE_ARRAY: AbilityDef = ability_from_data(
        AbilityId::LIGHT_STRIKE_ARRAY,
        &data::LINA_LIGHT_STRIKE_ARRAY,
    )
    .with_cast_range(
        CastRange::Value(&data::LINA_LIGHT_STRIKE_ARRAY_V.ability_cast_range),
    );
pub const FIERY_SOUL: AbilityDef = ability_from_data(
    AbilityId::FIERY_SOUL,
    &data::LINA_FIERY_SOUL,
);
pub const FLAME_CLOAK: AbilityDef = ability_from_data(
        AbilityId::FLAME_CLOAK,
        &data::LINA_FLAME_CLOAK,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const SLOW_BURN: AbilityDef = ability_from_data(
    AbilityId::SLOW_BURN,
    &data::LINA_SLOW_BURN,
);
pub const LAGUNA_BLADE: AbilityDef = ability_from_data(
        AbilityId::LAGUNA_BLADE,
        &data::LINA_LAGUNA_BLADE,
    )
    .with_block(BlockTiming::Cast);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::DRAGON_SLAVE,
    AbilityId::LIGHT_STRIKE_ARRAY,
    AbilityId::FIERY_SOUL,
    AbilityId::FLAME_CLOAK,
    AbilityId::LAGUNA_BLADE,
    AbilityId::SLOW_BURN,
];
const ABILITIES: &[AbilityDef] = &[
    DRAGON_SLAVE,
    LIGHT_STRIKE_ARRAY,
    FIERY_SOUL,
    FLAME_CLOAK,
    LAGUNA_BLADE,
    SLOW_BURN,
];
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::LINA_FIERY_SOUL.0, "modifier_lina_fiery_soul", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::fiery_soul),
    buff(EffectId::LINA_FLAME_CLOAK.0, "modifier_lina_flame_cloak", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::flame_cloak),
    debuff(EffectId::LINA_SLOW_BURN.0, "modifier_lina_slow_burn", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::LINA_LAGUNA_BLADE.0, "modifier_lina_laguna_blade", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::LINA_SUPER_CHARGED.0, "modifier_lina_super_charged", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::LINA,
        key: data::NPC_DOTA_HERO_LINA.key,
        unit: &LINA,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::SLOW_BURN),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LINA,
    ability_data: data::ABILITY_ROWS,
};
