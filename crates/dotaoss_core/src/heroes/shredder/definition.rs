pub const SHREDDER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_SHREDDER, 640);
pub const WHIRLING_DEATH: AbilityDef = ability_from_data(
    AbilityId::WHIRLING_DEATH,
    &data::SHREDDER_WHIRLING_DEATH,
);
pub const TIMBER_CHAIN: AbilityDef = ability_from_data(
        AbilityId::TIMBER_CHAIN,
        &data::SHREDDER_TIMBER_CHAIN,
    )
    .with_cast_range(
        CastRange::Value(&data::SHREDDER_TIMBER_CHAIN_V.ability_cast_range),
    );
pub const REACTIVE_ARMOR: AbilityDef = AbilityDef {
    passive: false,
    ..ability_from_data(AbilityId::REACTIVE_ARMOR, &data::SHREDDER_REACTIVE_ARMOR)
};
pub const FLAMETHROWER: AbilityDef = ability_from_data(
        AbilityId::FLAMETHROWER,
        &data::SHREDDER_FLAMETHROWER,
    )
    .with_hidden(false)
    .with_shard(true);
pub const CHAKRAM: AbilityDef = ability_from_data(
    AbilityId::CHAKRAM,
    &data::SHREDDER_CHAKRAM,
);
pub const RETURN_CHAKRAM: AbilityDef = ability_from_data(
        AbilityId::RETURN_CHAKRAM,
        &data::SHREDDER_RETURN_CHAKRAM,
    )
    .with_hidden(false)
    .with_ultimate(true)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL);
pub const EXPOSURE_THERAPY: AbilityDef = ability_from_data(
    AbilityId::EXPOSURE_THERAPY,
    &data::SHREDDER_EXPOSURE_THERAPY,
);
pub const ABILITIES: &[AbilityDef] = &[
    WHIRLING_DEATH,
    TIMBER_CHAIN,
    REACTIVE_ARMOR,
    FLAMETHROWER,
    CHAKRAM,
    RETURN_CHAKRAM,
    EXPOSURE_THERAPY,
];
pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::WHIRLING_DEATH_DEBUFF.0, "modifier_shredder_whirling_death_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::whirling_death_debuff),
    buff(EffectId::TIMBER_CHAIN.0, "modifier_shredder_timber_chain", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::REACTIVE_ARMOR_STACK.0, "modifier_shredder_reactive_armor_stack", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::reactive_armor_stack),
    buff(EffectId::REACTIVE_ARMOR_BOMB.0, "modifier_shredder_reactive_armor_bomb", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::FLAMETHROWER.0, "modifier_shredder_flamethrower", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::FLAMETHROWER_DAMAGE.0, "modifier_shredder_flamethrower_damage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::ImmediateNoFinal,
}).with_stat(stats::flamethrower_damage),
    buff(EffectId::CHAKRAM_DISARM.0, "modifier_shredder_chakram_disarm", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::CHAKRAM_DEBUFF.0, "modifier_shredder_chakram_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::chakram_debuff),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SHREDDER,
    key: "npc_dota_hero_shredder",
    unit: &SHREDDER,
    abilities: &[
        AbilityId::WHIRLING_DEATH,
        AbilityId::TIMBER_CHAIN,
        AbilityId::REACTIVE_ARMOR,
        AbilityId::FLAMETHROWER,
        AbilityId::CHAKRAM,
        AbilityId::RETURN_CHAKRAM,
        AbilityId::EXPOSURE_THERAPY,
    ],
    innate: Some(AbilityId::EXPOSURE_THERAPY),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SHREDDER,
    ability_data: data::ABILITY_ROWS,
};
