pub const SPLIT_EARTH_DATA: &AbilityData = &data::LESHRAC_SPLIT_EARTH;
pub const DIABOLIC_EDICT_DATA: &AbilityData = &data::LESHRAC_DIABOLIC_EDICT;
pub const LIGHTNING_STORM_DATA: &AbilityData = &data::LESHRAC_LIGHTNING_STORM;
pub const GREATER_LIGHTNING_STORM_DATA: &AbilityData = &data::LESHRAC_GREATER_LIGHTNING_STORM;
pub const DEFILEMENT_DATA: &AbilityData = &data::LESHRAC_DEFILEMENT;
pub const PULSE_NOVA_DATA: &AbilityData = &data::LESHRAC_PULSE_NOVA;
pub const LESHRAC: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_LESHRAC, 600);
pub const SPLIT_EARTH: AbilityDef = ability_from_data(
    AbilityId::SPLIT_EARTH,
    &data::LESHRAC_SPLIT_EARTH,
);
pub const DIABOLIC_EDICT: AbilityDef = ability_from_data(
    AbilityId::DIABOLIC_EDICT,
    &data::LESHRAC_DIABOLIC_EDICT,
);
pub const LIGHTNING_STORM: AbilityDef = ability_from_data(
        AbilityId::LIGHTNING_STORM,
        &data::LESHRAC_LIGHTNING_STORM,
    )
    .with_block(BlockTiming::Cast);
pub const GREATER_LIGHTNING_STORM: AbilityDef = ability_from_data(
        AbilityId::GREATER_LIGHTNING_STORM,
        &data::LESHRAC_GREATER_LIGHTNING_STORM,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const DEFILEMENT: AbilityDef = ability_from_data(
    AbilityId::DEFILEMENT,
    &data::LESHRAC_DEFILEMENT,
);
pub const PULSE_NOVA: AbilityDef = ability_from_data(
    AbilityId::PULSE_NOVA,
    &data::LESHRAC_PULSE_NOVA,
);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::SPLIT_EARTH,
    AbilityId::DIABOLIC_EDICT,
    AbilityId::LIGHTNING_STORM,
    AbilityId::GREATER_LIGHTNING_STORM,
    AbilityId::PULSE_NOVA,
    AbilityId::DEFILEMENT,
];
const ABILITIES: &[AbilityDef] = &[
    SPLIT_EARTH,
    DIABOLIC_EDICT,
    LIGHTNING_STORM,
    GREATER_LIGHTNING_STORM,
    PULSE_NOVA,
    DEFILEMENT,
];
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::LESHRAC_DIABOLIC_EDICT.0, "modifier_leshrac_diabolic_edict", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::LESHRAC_LIGHTNING_STORM_SLOW.0, "modifier_leshrac_lightning_storm_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::lightning_storm_slow),
    buff(EffectId::LESHRAC_NIHILISM.0, "modifier_leshrac_greater_lightning_storm", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::nihilism),
    debuff(EffectId::LESHRAC_NIHILISM_DEBUFF.0, "modifier_leshrac_greater_lightning_storm_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::LESHRAC_PULSE_NOVA.0, "modifier_leshrac_pulse_nova", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::pulse_nova),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::LESHRAC,
        key: data::NPC_DOTA_HERO_LESHRAC.key,
        unit: &LESHRAC,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::DEFILEMENT),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LESHRAC,
    ability_data: data::ABILITY_ROWS,
};
